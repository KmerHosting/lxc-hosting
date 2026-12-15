// Official HTTP reason phrases (RFC 9110 and friends). Error pages show these exactly as the
// title, in English and untranslated, next to the numeric code.
const PHRASES: Record<number, string> = {
  400: "Bad Request",
  401: "Unauthorized",
  402: "Payment Required",
  403: "Forbidden",
  404: "Not Found",
  405: "Method Not Allowed",
  406: "Not Acceptable",
  407: "Proxy Authentication Required",
  408: "Request Timeout",
  409: "Conflict",
  410: "Gone",
  411: "Length Required",
  412: "Precondition Failed",
  413: "Content Too Large",
  414: "URI Too Long",
  415: "Unsupported Media Type",
  416: "Range Not Satisfiable",
  417: "Expectation Failed",
  418: "I'm a teapot",
  421: "Misdirected Request",
  422: "Unprocessable Content",
  423: "Locked",
  424: "Failed Dependency",
  425: "Too Early",
  426: "Upgrade Required",
  428: "Precondition Required",
  429: "Too Many Requests",
  431: "Request Header Fields Too Large",
  451: "Unavailable For Legal Reasons",
  500: "Internal Server Error",
  501: "Not Implemented",
  502: "Bad Gateway",
  503: "Service Unavailable",
  504: "Gateway Timeout",
  505: "HTTP Version Not Supported",
  506: "Variant Also Negotiates",
  507: "Insufficient Storage",
  508: "Loop Detected",
  510: "Not Extended",
  511: "Network Authentication Required",
};

/** Official reason phrase for a status code; "Error" when the code is unknown. */
export function httpStatusPhrase(status: number): string {
  return PHRASES[status] ?? "Error";
}

/** Status carried by an error thrown from a loader or server function, when it has one. */
export function errorStatus(error: unknown): number | null {
  if (error == null || typeof error !== "object") return null;
  const record = error as { status?: unknown; statusCode?: unknown };
  const value = typeof record.statusCode === "number" ? record.statusCode : record.status;
  return typeof value === "number" && value >= 400 && value <= 599 ? value : null;
}
