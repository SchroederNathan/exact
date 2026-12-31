// Gives a page the pictures that `decode` of the app reads, as files that the browser shows.
const whole = (value, most) => Number.isInteger(value) && value > 0 && value <= most;
// A bitmap file is a header before the pixels, so the browser copies them and decodes nothing
// (https://learn.microsoft.com/windows/win32/api/wingdi/ns-wingdi-bitmapv4header).
// Chromium draws nothing if fewer than 12 bytes follow the 122 of the header, so 12 more stand there.
function bitmap(pixels, width, height) {
  const header = new DataView(new ArrayBuffer(134));
  const fields = {
    0: 0x4d42, 2: 134 + pixels.length, 10: 134, 14: 108, 18: width,
    // The first row is at the top, and a pixel has 32 bits in the places that the four masks name.
    22: -height, 26: 0x200001, 30: 3, 34: pixels.length, 54: 0xff, 58: 0xff00, 62: 0xff0000, 66: 0xff000000,
    70: 0x73524742,
  };
  for (const at in fields) header.setUint32(+at, fields[at], true);
  return new Blob([header, pixels], {type: "image/bmp"});
}
function draw(image, width, height) {
  const canvas = new OffscreenCanvas(width, height), context = canvas.getContext("2d");
  if (image instanceof ImageData) context.putImageData(image, 0, 0);
  else context.drawImage(image, 0, 0);
  return {canvas, pixels: () => context.getImageData(0, 0, width, height).data};
}
// Not every browser has to read the order of the bytes, the alpha and the direction of the rows.
const reads = (async () => {
  const wanted = [200, 100, 50, 255, 200, 100, 50, 128, 0, 0, 0, 0];
  const image = await createImageBitmap(bitmap(Uint8ClampedArray.from(wanted), 1, 3));
  // The canvas multiplies a colour by its alpha and rounds it.
  return draw(image, 1, 3).pixels().every((value, i) => Math.abs(value - wanted[i]) < 3);
})().catch(() => false);
async function picture(file, box) {
  const made = await decode(new Uint8Array(await file.arrayBuffer()), box);
  if (made == null) return null;
  const {width, height, data} = made, natural = made.natural ?? made;
  if (!whole(width, 8192) || !whole(height, 8192) || width * height > 16777216)
    throw Error("the decoder gave a picture of " + width + " by " + height + " pixels. It can have 16 megapixels and 8192 pixels on a side");
  if (!whole(natural.width, Infinity) || natural.width < width || !whole(natural.height, Infinity) || natural.height < height)
    throw Error("`natural` is the width and height of the original, which has at least the decoded pixels");
  // Each side can be rounded to a whole pixel.
  if (Math.abs(natural.width * height - natural.height * width) >= Math.max(natural.width, natural.height))
    throw Error("the decoded picture must have the same aspect ratio as the original");
  let pixels;
  if (made instanceof ImageBitmap) {
    pixels = draw(made, width, height).pixels();
    made.close();
  } else {
    if (data?.length !== width * height * 4) throw Error("`data` needs four bytes for each of the " + width + " by " + height + " pixels");
    pixels = new Uint8ClampedArray(data.buffer, data.byteOffset, data.length);
  }
  // A browser can take a bitmap whose alpha is 0 everywhere for one without alpha.
  let alpha = 3;
  while (pixels[alpha] === 0) alpha += 4;
  const shown = alpha < pixels.length && await reads
    ? bitmap(pixels, width, height)
    : await draw(new ImageData(pixels, width, height), width, height).canvas.convertToBlob();
  return {file: shown, width, height, natural: {width: natural.width, height: natural.height}};
}
onmessage = async ({data}) => {
  try { postMessage(await picture(...data)); }
  catch (error) { postMessage({error: String(error?.message ?? error)}); }
};
