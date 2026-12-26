// Screenshots of the Free VPS request. Each image is drawn again in the browser before it is sent:
// it gets small enough for the upload, stays readable, and loses its hidden data (place, device, date).

export const SCREENSHOT_COUNT = 5;
/** Small on purpose: five images go up in one request, and slow connections lost a 10 MB one. */
export const MAX_SCREENSHOT_BYTES = 400 * 1024;
/** Enough for a full phone or desktop screen; a larger drawing would not fit the size above anyway. */
const MAX_PIXELS = 4_000_000;
const MAX_SIDE = 16_000;

export type Screenshot = { file: File; url: string; sourceHash: string; hash: string };
export type ScreenshotProblem = "type" | "size";
export class ScreenshotError extends Error {
  constructor(readonly problem: ScreenshotProblem) {
    super(problem);
  }
}

/** The real type from the first bytes; null for anything but PNG, JPEG and WebP. */
export function imageType(bytes: Uint8Array): "image/png" | "image/jpeg" | "image/webp" | null {
  const text = (from: number, to: number) => String.fromCharCode(...bytes.slice(from, to));
  if (bytes[0] === 0x89 && text(1, 4) === "PNG") return "image/png";
  if (bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff) return "image/jpeg";
  if (text(0, 4) === "RIFF" && text(8, 12) === "WEBP") return "image/webp";
  return null;
}

/** 1, or less when the image is larger than a browser can draw. */
export function drawingScale(width: number, height: number): number {
  return Math.min(1, Math.sqrt(MAX_PIXELS / (width * height)), MAX_SIDE / Math.max(width, height));
}

export type Encode = (type: "image/png" | "image/jpeg", scale: number, quality?: number) => Promise<Blob | null>;

/**
 * The first version that fits `limit`: PNG first (sharp text), then JPEG with a slowly lower quality,
 * and only then a smaller picture, because small letters suffer most from a smaller size.
 */
export async function fitImage(encode: Encode, startScale: number, limit = MAX_SCREENSHOT_BYTES): Promise<Blob | null> {
  const png = await encode("image/png", startScale);
  if (png && png.size <= limit) return png;
  for (let scale = startScale; scale >= startScale * 0.3; scale *= 0.8) {
    for (const quality of [0.92, 0.85, 0.75]) {
      const jpeg = await encode("image/jpeg", scale, quality);
      if (jpeg && jpeg.size <= limit) return jpeg;
    }
  }
  return null;
}

async function sha256(data: ArrayBuffer) {
  const digest = await crypto.subtle.digest("SHA-256", data);
  return Array.from(new Uint8Array(digest), (byte) => byte.toString(16).padStart(2, "0")).join("");
}

/** Checks, shrinks and cleans one chosen file. Throws ScreenshotError when it cannot be used. */
export async function prepareScreenshot(file: File): Promise<Screenshot> {
  const source = await file.arrayBuffer().catch(() => null);
  if (!source || !imageType(new Uint8Array(source, 0, Math.min(12, source.byteLength)))) throw new ScreenshotError("type");
  const bitmap = await createImageBitmap(file, { imageOrientation: "from-image" }).catch(() => null);
  if (!bitmap) throw new ScreenshotError("type");
  const canvas = document.createElement("canvas");
  try {
    const encode: Encode = (type, scale, quality) => {
      canvas.width = Math.max(1, Math.round(bitmap.width * scale));
      canvas.height = Math.max(1, Math.round(bitmap.height * scale));
      const context = canvas.getContext("2d");
      if (!context) return Promise.resolve(null);
      context.imageSmoothingQuality = "high";
      // JPEG has no transparency: see-through parts become white, not black.
      context.fillStyle = "#ffffff";
      context.fillRect(0, 0, canvas.width, canvas.height);
      context.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
      return new Promise((resolve) => canvas.toBlob(resolve, type, quality));
    };
    const blob = await fitImage(encode, drawingScale(bitmap.width, bitmap.height));
    if (!blob) throw new ScreenshotError("size");
    // A plain name: the original one can say who or what the picture is about.
    const clean = new File([blob], blob.type === "image/png" ? "screenshot.png" : "screenshot.jpg", { type: blob.type });
    return { file: clean, url: URL.createObjectURL(clean), sourceHash: await sha256(source), hash: await sha256(await blob.arrayBuffer()) };
  } finally {
    bitmap.close();
    canvas.width = canvas.height = 0;
  }
}

/** Same file, or the same picture saved again under another name. */
export function isSameScreenshot(a: Pick<Screenshot, "hash" | "sourceHash">, b: Pick<Screenshot, "hash" | "sourceHash">) {
  return a.sourceHash === b.sourceHash || a.hash === b.hash;
}
