export async function api(path, data, signal, session) {
  const headers = {
    "X-Toolbench-Token": document.querySelector("meta[name=toolbench-token]")
      .content,
  };
  if (session) headers["X-Vault-Session"] = session;
  const options = { headers, signal };
  if (data !== undefined) {
    headers["Content-Type"] = "application/json";
    options.method = "POST";
    options.body = JSON.stringify(data);
  }
  const response = await fetch("/api/" + path, options);
  if (
    response.ok &&
    ["application/pdf", "application/zip"].includes(
      response.headers.get("Content-Type"),
    )
  )
    return response.blob();
  let result;
  try {
    result = await response.json();
  } catch (err) {
    if (signal?.aborted) throw err;
    throw Object.assign(
      Error(`Unexpected server response (HTTP ${response.status})`),
      {
        status: response.status,
      },
    );
  }
  if (!response.ok)
    throw Object.assign(
      Error(result?.error || `Request failed (HTTP ${response.status})`),
      { status: response.status },
    );
  return result;
}
