package android.graphics;

import android.content.res.AssetManager;
import android.util.Size;
import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.IOException;
import java.nio.ByteBuffer;
import javax.imageio.ImageIO;

// Supply the real PNG header before returning the requested bitmap size.
// The image store records both dimensions for the same cache entry.
public class ImageDecoder {
    public record Source(File file, byte[] bytes) {}
    public record ImageInfo(Size size) {
        public Size getSize() { return size; }
        public String getMimeType() { return "image/png"; }
    }

    private Size target;
    public void setAllocator(int allocator) {}
    public void setMemorySizePolicy(int policy) {}
    public void setTargetSize(int width, int height) {
        target = new Size(width, height);
    }

    public interface OnHeaderDecodedListener {
        void onHeaderDecoded(ImageDecoder decoder, ImageInfo info, Source source);
    }

    public static Source createSource(AssetManager assets, String path) {
        return new Source(new File(assets.root(), path), null);
    }

    public static Source createSource(ByteBuffer buffer) {
        byte[] bytes = new byte[buffer.remaining()];
        buffer.get(bytes);
        return new Source(null, bytes);
    }

    public static Bitmap decodeBitmap(Source source, OnHeaderDecodedListener listener) throws IOException {
        var image = source.file() != null
            ? ImageIO.read(source.file())
            : ImageIO.read(new ByteArrayInputStream(source.bytes()));
        if (image == null) throw new IOException("invalid image");
        var decoder = new ImageDecoder();
        var natural = new Size(image.getWidth(), image.getHeight());
        listener.onHeaderDecoded(decoder, new ImageInfo(natural), source);
        var target = decoder.target == null ? natural : decoder.target;
        return Bitmap.createBitmap(target.getWidth(), target.getHeight(), Bitmap.Config.ARGB_8888);
    }
}
