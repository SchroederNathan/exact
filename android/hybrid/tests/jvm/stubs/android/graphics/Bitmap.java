package android.graphics;

public class Bitmap {
    public enum Config {
        ARGB_8888
    }

    private final int width;
    private final int height;
    final int[] pixels;
    private boolean recycled;

    private Bitmap(int width, int height) {
        this.width = width;
        this.height = height;
        this.pixels = new int[width * height];
    }

    public static Bitmap createBitmap(int width, int height, Config config) {
        return new Bitmap(width, height);
    }

    public static Bitmap createBitmap(int[] colors, int width, int height, Config config) {
        var result = new Bitmap(width, height);
        System.arraycopy(colors, 0, result.pixels, 0, result.pixels.length);
        return result;
    }

    public int getAllocationByteCount() { return pixels.length * Integer.BYTES; }
    public void recycle() { recycled = true; }

    public void getPixels(int[] out, int offset, int stride, int x, int y, int w, int h) {
        if (recycled) throw new IllegalStateException("recycled bitmap");
        for (int row = 0; row < h; ++row) {
            System.arraycopy(pixels, (y + row) * width + x, out, offset + row * stride, w);
        }
    }

    public void prepareToDraw() {}

    public int getWidth() {
        return width;
    }

    public int getHeight() {
        return height;
    }

    public int getPixel(int x, int y) {
        if (recycled) throw new IllegalStateException("recycled bitmap");
        return pixels[y * width + x];
    }

    public void setPixel(int x, int y, int color) {
        pixels[y * width + x] = color;
    }
}
