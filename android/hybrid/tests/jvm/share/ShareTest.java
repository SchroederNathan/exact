package exact.android;

import android.content.ActivityNotFoundException;
import android.content.ContentProvider;
import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.database.MatrixCursor;
import exact.modules.exact_share.SharedPngs;
import exact.modules.exact_share.ShownFiles;
import java.io.File;
import java.io.FileNotFoundException;
import java.nio.file.Files;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;

final class HapticNative {
    static byte[] take(long handle) { return null; }
}

final class SoundsKt {
    static void drainSounds(ExactActivity activity, long handle) {}
}

final class OpenUrlNative {
    static String[] launches;
    static String[] take(long handle, long epoch) { return launches; }
}

final class ExactDialogHost {
    boolean isExposed$main(int id) { return id == 0; }
    ExactCanvasView sheetCanvasFor(SceneNode node) { return null; }
}

class CaptureActivity extends Context {
    protected void onDestroy() {}
}

final class ExactActivity extends LaunchQueueActivity {
    final PixelGridTest.Page page = new PixelGridTest.Page(1, 0);
    final LinkedBlockingQueue<Runnable> ui = new LinkedBlockingQueue<>();
    final List<Intent> launches = new ArrayList<>();
    final Thread main = Thread.currentThread();
    Thread writer;
    SceneState getScene$main() { return page.scene; }
    ExactCanvasView getCanvasView$main() { return page.view; }
    ExactDialogHost getDialogHost$main() { return new ExactDialogHost(); }
    boolean isDestroyed() { return false; }
    boolean isFinishing() { return false; }
    @Override public File getCacheDir() {
        writer = Thread.currentThread();
        return super.getCacheDir();
    }
    void postOwnerResult$main(Runnable run) { ui.add(run); }
    ContentProvider files;
    boolean hasViewer = true;
    boolean mayStart = true;
    ContentResolver getContentResolver() { return new ContentResolver(files); }
    void startActivity(Intent intent) {
        if (!mayStart) throw new SecurityException();
        if (!hasViewer && !intent.chooser) throw new ActivityNotFoundException();
        launches.add(intent);
    }

    void runNext() throws Exception {
        Runnable next = ui.poll(20, TimeUnit.SECONDS);
        if (next == null) throw new AssertionError("missing launch");
        next.run();
    }
}

public final class ShareTest {
    private static void refused(SharedPngs provider, Uri uri, String mode) throws Exception {
        try {
            provider.openFile(uri, mode);
            throw new AssertionError("opened " + uri + " for " + mode);
        } catch (Exception e) {
            if (!(e instanceof FileNotFoundException || e instanceof SecurityException)) throw e;
        }
    }

    private static void picture(SharedPngs provider, Uri uri, int width) throws Exception {
        assert uri.getScheme().equals("content");
        assert uri.getAuthority().equals("dev.exact.test.exact-share");
        assert provider.getType(uri).equals("image/png");
        var read = provider.openFile(uri, "r");
        assert read.mode() == 0x10000000;
        // Bitmap.compress in the JVM host writes dimensions before pixels.
        assert java.nio.ByteBuffer.wrap(Files.readAllBytes(read.file().toPath())).getInt() == width;
        refused(provider, uri, "rw");
        refused(provider, Uri.parse(uri.toString().replace("-share/", ".other/")), "r");
        refused(provider, Uri.parse(uri.toString().replace("-share/", "-share/sub/")), "r");
        var row = (MatrixCursor) provider.query(uri, null, null, null, null);
        assert row.values.equals(List.of(read.file().getName(), read.file().length()));
    }

    /** What one share of files sends, or null when it is refused. */
    private static Intent sent(ExactActivity app, String fields) throws Exception {
        int before = app.launches.size();
        ShareKt.share(app, "\0" + fields, () -> true);
        app.runNext();
        assert !app.getPreparing$main();
        return app.launches.size() == before ? null : app.launches.get(before);
    }

    private static List<String> names(ExactActivity app, String folder) {
        String[] names = new File(app.getCacheDir(), folder).list();
        return names == null ? List.of() : List.of(names);
    }

    private static void files(ExactActivity app) throws Exception {
        var provider = new ShownFiles();
        provider.context = app;
        app.files = provider;
        var papers = app.getFilesDir().toPath().resolve("data/papers");
        Files.createDirectories(papers);
        var plan = Files.writeString(papers.resolve("floor plan.pdf"), "first");
        Files.writeString(papers.resolve("words.csv"), "word,count");
        Files.writeString(papers.resolve("two.pdf"), "second");

        var one = sent(app, "\u00010 app:/data/papers/floor plan.pdf\0Plans\0Here");
        assert one.action.equals("android.intent.action.SEND") && one.type.equals("application/pdf");
        assert one.flags == 1 && "Here".equals(one.extras.get("android.intent.extra.TEXT"));
        var uri = one.clip.items.get(0).uri();
        assert uri.equals(one.extras.get("android.intent.extra.STREAM"));
        assert uri.getAuthority().equals("dev.exact.test.exact-show");
        assert uri.getLastPathSegment().equals("floor plan.pdf");
        Files.writeString(plan, "a later edit");
        assert Files.readString(provider.openFile(uri, "r").file().toPath()).equals("first");

        var pair = sent(app, "\u00010 app:/data/papers/two.pdf\u00010 app:/data/papers/floor plan.pdf\0\0");
        assert pair.action.equals("android.intent.action.SEND_MULTIPLE") && pair.type.equals("application/pdf");
        var mixed = sent(app, "7,3,4\u00010 app:/data/papers/two.pdf\u00011 app:/data/papers/words.csv\0\0");
        assert mixed.type.equals("*/*") && mixed.clip.items.size() == 4;
        var order = mixed.clip.items.stream().map(item -> item.uri().getLastPathSegment()).toList();
        assert order.get(0).equals("two.pdf") && order.get(1).endsWith(".png") : order;
        assert order.get(2).equals("words.csv") && order.get(3).endsWith(".png") : order;

        var copies = names(app, "exact-show");
        var pictures = names(app, "exact-share");
        Files.write(papers.resolve("half.pdf"), new byte[9 << 20]);
        Files.createSymbolicLink(papers.resolve("link.pdf"), plan);
        for (String refused : List.of(
            "\u00010 app:/data/papers/missing.pdf", "\u00010 app:/data/papers/link.pdf",
            "\u00010 app:/data/other.pdf", "\u00010 app:/data/papers/../other.pdf",
            "\u00010 app:/data/papers/half.pdf\u00010 app:/data/papers/half.pdf",
            "7,3\u00011 app:/data/papers/missing.pdf"
        )) {
            assert sent(app, refused + "\0Title\0private") == null : "shared " + refused;
            assert names(app, "exact-show").equals(copies) && names(app, "exact-share").equals(pictures) : refused;
        }
        assert SharePicturesKt.commonType(java.util.Set.of("image/png", "image/jpeg")).equals("image/*");
    }

    public static void main(String[] args) throws Exception {
        var app = new ExactActivity();
        app.storage = new File(args[0]);
        app.page.scene.setRevision(7);
        for (int i : new int[]{3, 4}) app.page.node(i, 2, 0, 0, i, 4).setBgColor(0xff00ff00);
        app.page.node(5, 2, 0, 0, 2048, 2049);
        for (String ids : List.of("7" + ",3".repeat(17), "7,5,5")) {
            SharePicturesKt.sharePictures(app, ids, new Intent("limit"), () -> true);
            assert !app.getPreparing$main() : "accepted " + ids;
        }
        OpenUrlNative.launches = new String[] {
            "\0" + "6,3\0Stale\0private", "\0" + "7,3,404\0Partial\0private",
            "\0" + "7,3\0Card\0", "https://example.com", "\0" + "7,4,3\0Pair\0caption"
        };
        OpenUrlKt.drainActions(app, 1, 1, () -> true);
        app.runNext();
        app.runNext();
        assert app.writer != null && app.writer != app.main && !app.writer.getName().equals("ExactOwner");
        app.runNext();
        assert app.ui.isEmpty() && app.launches.size() == 3;
        var single = app.launches.get(0);
        assert single.action.equals("android.intent.action.SEND");
        assert app.launches.get(1).action.equals("android.intent.action.VIEW");
        var pair = app.launches.get(2);
        assert pair.action.equals("android.intent.action.SEND_MULTIPLE");
        assert "caption".equals(pair.extras.get("android.intent.extra.TEXT"));
        var provider = new SharedPngs();
        provider.context = app;
        for (var send : List.of(single, pair)) {
            assert send.flags == 1 && send.type.equals("image/png");
            var stream = send.extras.get("android.intent.extra.STREAM");
            var streams = send == single ? List.of(stream) : (List<?>) stream;
            assert streams.size() == (send == single ? 1 : 2);
            assert send.clip.items.size() == streams.size();
            for (int i = 0; i < streams.size(); i++) {
                var uri = send.clip.items.get(i).uri();
                assert uri.equals(streams.get(i));
                picture(provider, uri, send == pair && i == 0 ? 4 : 3);
            }
        }
        var folder = new File(app.getCacheDir(), "exact-share");
        SharePicturesKt.sharePictures(app, "7,3", new Intent("cancel"), () -> false);
        app.runNext();
        app.runNext();
        assert folder.list().length == 3 && app.launches.size() == 3;
        var uri = single.clip.items.get(0).uri();
        var unknown = (MatrixCursor) provider.query(uri, new String[]{null, "_data"}, null, null, null);
        assert unknown.count == 0;
        var size = (MatrixCursor) provider.query(uri, new String[]{"_data", "_size"}, null, null, null);
        var file = provider.openFile(uri, "r").file();
        assert size.values.equals(List.of(file.length()));
        assert file.setLastModified(System.currentTimeMillis() + 60_000);
        assert provider.openFile(uri, "r").file().equals(file);
        assert file.setLastModified(System.currentTimeMillis() + 3_660_000);
        refused(provider, uri, "r");
        assert file.setLastModified(1);
        refused(provider, uri, "r");
        var expired = (MatrixCursor) provider.query(uri, null, null, null, null);
        assert expired.count == 0;

        files(app);
        int launched = app.launches.size();
        SharePicturesKt.sharePictures(app, "7,3", new Intent("retired"), () -> false);
        app.inLaunchOrder$main(() -> { throw new AssertionError("ran a waiting launch after destruction"); });
        app.onDestroy();
        app.runNext();
        app.runNext();
        assert !app.getPreparing$main() && app.launches.size() == launched;
    }
}
