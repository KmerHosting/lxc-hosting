//! Self-contained fallback error page (src/lib/error-page.ts) and the official HTTP reason
//! phrases (src/lib/http-status.ts).

/// Official reason phrase for a status code; "Error" when the code is unknown.
pub fn http_status_phrase(status: u16) -> &'static str {
    match status {
        400 => "Bad Request",
        401 => "Unauthorized",
        402 => "Payment Required",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        407 => "Proxy Authentication Required",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        411 => "Length Required",
        412 => "Precondition Failed",
        413 => "Content Too Large",
        414 => "URI Too Long",
        415 => "Unsupported Media Type",
        416 => "Range Not Satisfiable",
        417 => "Expectation Failed",
        418 => "I'm a teapot",
        421 => "Misdirected Request",
        422 => "Unprocessable Content",
        423 => "Locked",
        424 => "Failed Dependency",
        425 => "Too Early",
        426 => "Upgrade Required",
        428 => "Precondition Required",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        451 => "Unavailable For Legal Reasons",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        505 => "HTTP Version Not Supported",
        506 => "Variant Also Negotiates",
        507 => "Insufficient Storage",
        508 => "Loop Detected",
        510 => "Not Extended",
        511 => "Network Authentication Required",
        _ => "Error",
    }
}

/// The page shown when a request fails before the interface can render anything.
pub fn render_error_page(status: u16) -> String {
    let phrase = http_status_phrase(status);
    TEMPLATE.replace("{status}", &status.to_string()).replace("{phrase}", phrase)
}

const TEMPLATE: &str = r#"<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <title>{status} {phrase}</title>
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <meta name="robots" content="noindex" />
    <style>
      :root { color-scheme: light dark; --bg: #fff; --fg: #161616; --muted: #525252; --line: rgba(22,22,22,.13); --brand: #1a73e8; }
      @media (prefers-color-scheme: dark) { :root { --bg: #161616; --fg: #f4f4f4; --muted: #c6c6c6; --line: rgba(244,244,244,.13); --brand: #78a9ff; } }
      * { box-sizing: border-box; }
      body { margin: 0; min-height: 100dvh; display: grid; place-items: center; overflow: hidden; padding: 4rem 1.5rem; position: relative; background: var(--bg); color: var(--fg); font: 16px/1.5 "Google Sans Flex", system-ui, -apple-system, "Segoe UI", sans-serif; }
      .code { position: absolute; inset: 50% 0 auto; margin: 0; transform: translateY(-56%); text-align: center; font-size: clamp(9rem, 34vw, 26rem); font-weight: 600; letter-spacing: -0.05em; line-height: 1; color: transparent; -webkit-text-stroke: 1px var(--line); user-select: none; pointer-events: none; }
      .body { position: relative; display: grid; gap: 1rem; justify-items: center; max-width: 34rem; text-align: center; }
      h1 { margin: 0; font-size: clamp(1.75rem, 4.5vw, 2.625rem); font-weight: 300; line-height: 1.19; }
      p { margin: 0; color: var(--muted); }
      .actions { display: flex; flex-wrap: wrap; gap: .5rem; justify-content: center; margin-top: 1rem; }
      .btn { display: inline-flex; align-items: center; min-height: 3rem; padding: 0 1.5rem; border: 1px solid var(--brand); border-radius: .75rem; background: var(--brand); color: #fff; font: inherit; text-decoration: none; cursor: pointer; }
      .btn:hover { background: color-mix(in srgb, var(--brand) 85%, #000); }
      .btn.tertiary { background: transparent; color: var(--brand); }
      .btn.tertiary:hover { background: color-mix(in srgb, var(--brand) 14%, transparent); border-color: transparent; }
      @media (prefers-color-scheme: dark) { .btn { color: #161616; } }
    </style>
  </head>
  <body>
    <p class="code" aria-hidden="true">{status}</p>
    <main class="body">
      <h1>{phrase}</h1>
      <p>The page could not be displayed. Try again in a moment.</p>
      <div class="actions">
        <button class="btn" type="button" onclick="location.reload()">Try again</button>
        <a class="btn tertiary" href="/">Go to home</a>
        <a class="btn tertiary" href="mailto:support@kmerhosting.com">Contact support</a>
      </div>
    </main>
  </body>
</html>"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phrases_and_page() {
        assert_eq!(http_status_phrase(404), "Not Found");
        assert_eq!(http_status_phrase(499), "Error");
        let page = render_error_page(503);
        assert!(page.contains("<title>503 Service Unavailable</title>"));
        assert!(page.contains("<h1>Service Unavailable</h1>"));
    }
}
