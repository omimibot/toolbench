import sys
import tkinter as tk

root = tk.Tk()
root.withdraw()
root.title(sys.argv[2])
root.overrideredirect(True)
root.attributes("-topmost", True)
source = tk.PhotoImage(data=sys.stdin.buffer.read(), format="png")
label = tk.Label(root, bd=0, bg="white", highlightthickness=0)
label.pack()
opacity = int(sys.argv[1])


def adjust_opacity(delta):
    global opacity
    opacity = max(20, min(100, opacity + delta))
    root.attributes("-alpha", opacity / 100)


# Tk supports integer zoom and subsampling. Always resample the original.
w, h = source.width(), source.height()
scales = [1 / i for i in range(16, 1, -1)]
scales += [i for i in range(1, 9) if w * h * i * i <= 25_000_000
           and max(w, h) * i <= 8192]
initial = min(1, 1000 / w, 800 / h) * int(sys.argv[3]) / 100
level = min(range(len(scales)), key=lambda i: abs(scales[i] - initial))


def zoom(delta):
    global level
    level = max(0, min(len(scales) - 1, level + delta))
    scale = scales[level]
    if scale < 1:
        image = source.subsample(round(1 / scale))
    elif scale > 1:
        image = source.zoom(scale)
    else:
        image = source
    label.configure(image=image)
    label.image = image


def start(event):
    root.focus_force()
    root.anchor = (event.x_root - root.winfo_x(), event.y_root - root.winfo_y())


def move(event):
    x = event.x_root - root.anchor[0]
    y = event.y_root - root.anchor[1]
    root.geometry(f"+{x}+{y}")


root.bind("<Button-1>", start)
root.bind("<B1-Motion>", move)
root.bind("<Button-4>", lambda e: zoom(1))
root.bind("<Button-5>", lambda e: zoom(-1))
for key in ("plus", "equal", "KP_Add"):
    root.bind(f"<{key}>", lambda e: adjust_opacity(5))
for key in ("minus", "KP_Subtract"):
    root.bind(f"<{key}>", lambda e: adjust_opacity(-5))
for key in ("<Escape>", "<Button-3>", "<Double-Button-1>"):
    root.bind(key, lambda e: root.destroy())
zoom(0)
adjust_opacity(0)
root.deiconify()
root.after_idle(root.focus_force)
root.mainloop()
