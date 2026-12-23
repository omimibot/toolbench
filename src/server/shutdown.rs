use std::{
    future::Future,
    io,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::TcpStream,
    time::{Instant, Sleep},
};

pub async fn signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let Ok(mut term) = signal(SignalKind::terminate()) else {
            let _ = tokio::signal::ctrl_c().await;
            return;
        };
        tokio::select! {_=term.recv()=>{},_=tokio::signal::ctrl_c()=>{}}
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

// Hyper starts its header timer during keep-alive too. Track the first
// byte separately to allow 60s idle but only 5s to finish each header.
#[derive(Clone, Copy)]
enum Phase {
    Idle(Instant),
    Header(Instant),
    Serving,
}
#[derive(Clone)]
pub struct Clock(Arc<Mutex<Phase>>);
impl Clock {
    fn phase(&self) -> std::sync::MutexGuard<'_, Phase> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn begin_body(&self) -> Instant {
        let mut phase = self.phase();
        let start = match *phase {
            Phase::Header(t) => t,
            _ => Instant::now(),
        };
        *phase = Phase::Serving;
        start + Duration::from_secs(30)
    }
    pub fn idle(&self) {
        *self.phase() = Phase::Idle(Instant::now())
    }
}
pub struct Timed {
    stream: TcpStream,
    idle_limit: Duration,
    clock: Clock,
    timer: Pin<Box<Sleep>>,
}
impl Timed {
    pub fn new(stream: TcpStream) -> (Self, Clock) {
        Self::with_idle_limit(stream, Duration::from_secs(60))
    }
    pub fn with_idle_limit(stream: TcpStream, idle_limit: Duration) -> (Self, Clock) {
        let clock = Clock(Arc::new(Mutex::new(Phase::Header(Instant::now()))));
        (
            Self {
                stream,
                idle_limit,
                clock: clock.clone(),
                timer: Box::pin(tokio::time::sleep(Duration::ZERO)),
            },
            clock,
        )
    }
}
impl AsyncRead for Timed {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let phase = *self.clock.phase();
        let deadline = match phase {
            Phase::Header(t) => Some(t + Duration::from_secs(5)),
            Phase::Idle(t) => Some(t + self.idle_limit),
            Phase::Serving => None,
        };
        if let Some(t) = deadline {
            self.timer.as_mut().reset(t);
            if self.timer.as_mut().poll(cx).is_ready() {
                return Poll::Ready(Err(io::ErrorKind::TimedOut.into()));
            }
        }
        let result = Pin::new(&mut self.stream).poll_read(cx, buf);
        if result.is_ready() && matches!(phase, Phase::Idle(_)) {
            *self.clock.phase() = Phase::Header(Instant::now())
        }
        result
    }
}
impl AsyncWrite for Timed {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}
