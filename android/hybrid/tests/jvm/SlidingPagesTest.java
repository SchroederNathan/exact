package exact.android;

import android.animation.ValueAnimator;
import android.content.Context;
import android.content.res.AssetManager;
import android.graphics.Canvas;
import android.graphics.RenderNode;
import android.os.SystemClock;
import exact.android.images.ImageStore;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import kotlin.Unit;
import static exact.android.CanvasPredictiveBackKt.*;
import static exact.android.SceneKt.*;
import static exact.android.SceneMetadataKt.ENTRIES_TAIL_MAGIC;

// What the production canvas draws while a page opens or closes without a finger. One dp is one pixel.
final class SlidingPagesTest {
    private static final int RED = 0xffff0000;
    private static final int GREEN = 0xff00ff00;
    private static final int BLUE = 0xff0000ff;
    private final SceneState scene = new SceneState();
    private final ExactCanvasView canvas;
    private int now = 1000;

    private final int width;
    private final int direction;

    private SlidingPagesTest() {
        this(0, 400, 0);
    }

    /** A red page (2). A green one (3) opens over it. */
    private SlidingPagesTest(int left, int width, int direction) {
        this.width = width;
        this.direction = direction;
        node(1, 0).setChildren(new int[]{2});
        scene.getNodes().get(1).setX(left);
        page(2, RED);
        scene.setRoots(new int[]{1});
        var context = new Context();
        context.getResources().getDisplayMetrics().density = 1;
        canvas = new ExactCanvasView(context, scene, new TextMeasurer(1, null, null),
                new ImageStore(), new ExactVectorRenderer(new AssetManager()), new ExactThemeState(),
                (revision, id, generation) -> Unit.INSTANCE, (id, y) -> Unit.INSTANCE,
                (revision, id, generation, kind, value) -> Unit.INSTANCE, () -> Unit.INSTANCE);
        canvas.setSizeForTest(400, 700);
        SystemClock.setUptimeMillisForTest(now);
        change(new int[0], 2);
    }

    private SceneNode node(int id, int parent) {
        var node = new SceneNode(id);
        node.setParentId(parent);
        node.setKind(KIND_BOX);
        node.setWidth(width);
        node.setHeight(700);
        scene.getNodes().put(id, node);
        return node;
    }

    private void page(int id, int color) {
        node(id, 1).setChildren(new int[]{id * 10});
        var card = node(id * 10, id);
        card.setHeight(100);
        card.setBgColor(color);
    }

    /** The name that a shared element has. Another element with the same name flies out of it. */
    private void name(int id, String name) {
        var buf = ByteBuffer.allocate(64).order(ByteOrder.LITTLE_ENDIAN);
        if (name == null) buf.put((byte) 0);
        else buf.put((byte) 0x26).putInt(name.length()).put(name.getBytes());
        buf.flip();
        scene.getShared$main().read(scene, scene.getNodes().get(id), buf);
    }

    /** Show the last of these pages over the others. */
    private void change(int[] removed, int... pages) {
        change(false, removed, pages);
    }

    /** `still` is what `motion(transition="none")` adds. */
    private void change(boolean still, int[] removed, int... pages) {
        for (int id : pages) scene.getNodes().get(id).setFlags(direction | (id == pages[pages.length - 1] ? 0 : FLAG_COVERED));
        var buf = ByteBuffer.allocate(512).order(ByteOrder.LITTLE_ENDIAN);
        buf.putLong(now).putInt(0).put((byte) 0).putInt(1).putInt(1).putInt(removed.length);
        for (int id : removed) buf.putInt(id);
        buf.putInt(0).putInt(1).putInt(1).put((byte) MASK_CHILDREN).putInt(pages.length);
        for (int id : pages) buf.putInt(id);
        for (int i = 0; i < 4; i++) buf.putInt(0);
        buf.putInt(ENTRIES_TAIL_MAGIC).putInt(pages.length);
        for (int i = 0; i < pages.length; i++) {
            buf.putLong(pages[i]).putInt(pages[i]).putInt(1).putFloat(0).putFloat(0).putInt(i).putInt(0);
            int back = pages.length == 1 ? 0 : i == pages.length - 1 ? 8 : i == pages.length - 2 ? 16 : 0;
            buf.put((byte) 0).put((byte) 0).put((byte) (1 | back)).put((byte) 0);
        }
        if (still) buf.putInt(0x45584D54);
        scene.applyDelta(Arrays.copyOf(buf.array(), buf.position()));
        canvas.onSceneUpdated();
        onPredictiveBackSceneUpdated(canvas, false);
    }

    private void open() {
        page(3, GREEN);
        change(new int[0], 2, 3);
    }

    /** Move a name to a new element further down the page. */
    private void card(int page, String name) {
        name(page * 10, null);
        node(page * 10 + 1, page).setY(300);
        scene.getNodes().get(page * 10 + 1).setBgColor(GREEN);
        scene.getNodes().get(page).setChildren(new int[]{page * 10, page * 10 + 1});
        name(page * 10 + 1, name);
    }

    private boolean flies() {
        return scene.getShared$main().getFlying();
    }

    private boolean slides() {
        return canvas.getPredictiveBack$main().getSliding();
    }

    private void close() {
        change(new int[]{3, 30}, 2);
    }

    /** What is drawn so many milliseconds later. */
    private Canvas after(int later) {
        now += later;
        SystemClock.setUptimeMillisForTest(now);
        var frame = canvas.frameForTest;
        canvas.frameForTest = null;
        if (frame != null) frame.run();
        var draw = new Canvas();
        canvas.draw(draw);
        return draw;
    }

    private static List<RenderNode> pictures(Canvas canvas, String label) {
        return canvas.drawn.keySet().stream().filter(node -> node.label.equals(label)).toList();
    }

    private static boolean shows(Canvas canvas, int color) {
        return canvas.ops.stream().anyMatch(op -> op.color == color)
            || canvas.drawn.keySet().stream().anyMatch(node -> shows(node.recorded, color));
    }

    /** The opacity of the layer that the page beneath has, or 255 without one. */
    private static int layer(Canvas canvas) {
        return canvas.ops.stream().filter(op -> op.op.equals("saveLayerAlpha")).mapToInt(op -> op.alpha).findFirst().orElse(255);
    }

    /** From where to where a picture shows across the window. */
    private static List<Float> across(Canvas canvas, RenderNode picture) {
        var saved = new ArrayList<float[]>();
        float[] now = {0, 0, 400};
        for (var op : canvas.ops.subList(0, canvas.drawn.get(picture))) {
            if (op.op.startsWith("save")) saved.add(now.clone());
            else if (op.op.equals("restore")) {
                now = saved.get(op.alpha - 1);
                saved.subList(op.alpha - 1, saved.size()).clear();
            } else if (op.op.equals("translate")) now[0] += op.l;
            else if (op.op.equals("clipRect")) {
                now[1] = Math.max(now[1], now[0] + op.l);
                now[2] = Math.min(now[2], now[0] + op.r);
            }
        }
        float left = now[0] + picture.x;
        return List.of(Math.max(now[1], left), Math.min(now[2], left + picture.getWidth()));
    }

    private static void same(Object expected, Object actual, String why) {
        if (!expected.equals(actual)) throw new AssertionError(why + ": expected " + expected + ", got " + actual);
    }

    private void rests(int color, String why) {
        var draw = after(300);
        same(List.of(true, false), List.of(shows(draw, color), shows(draw, color == RED ? GREEN : RED)), why);
        same(0, pictures(draw, "pb-exit").size() + pictures(draw, "page-leaving").size(), why + ", with no picture");
        same(true, canvas.frameForTest == null, why + ", and asks for no frame");
    }

    private static void opens() {
        var trial = new SlidingPagesTest();
        trial.open();
        var draw = trial.after(0);
        same(true, shows(draw, RED), "the old page shows first");
        same(false, shows(draw, GREEN), "the new page does not");
        draw = trial.after(60);
        same(true, shows(draw, RED) && layer(draw) > 0 && layer(draw) < 255, "the old page fades out");
        draw = trial.after(140);
        same(false, shows(draw, RED), "the old page is gone");
        same(true, pictures(draw, "pb-exit").get(0).alpha > 0.4f, "the new page fades in");
        trial.rests(GREEN, "the new page is in place");
    }

    private static void closes() {
        var trial = new SlidingPagesTest();
        trial.open();
        trial.rests(GREEN, "open");
        trial.close();
        var draw = trial.after(0);
        var picture = pictures(draw, "page-leaving").get(0);
        same(true, shows(picture.recorded, GREEN), "the picture holds the page");
        same(List.of(1f, 0f), List.of(picture.alpha, picture.x + 0f), "as it was");
        same(false, shows(draw, RED), "the page beneath waits");
        draw = trial.after(60);
        same(picture, pictures(draw, "page-leaving").get(0), "one picture for all frames");
        same(true, picture.alpha < 0.5f && picture.x > 5, "it goes");
        draw = trial.after(140);
        same(0, pictures(draw, "page-leaving").size(), "it is gone");
        same(true, shows(draw, RED) && layer(draw) > 100, "the page beneath fades in");
        trial.rests(RED, "the page beneath is in place");
    }

    private static void turnsRoundOnTheWay() {
        var trial = new SlidingPagesTest();
        trial.open();
        trial.after(100);
        trial.close();
        same(1, pictures(trial.after(0), "page-leaving").size(), "a page that closes while it opens");
        trial.after(100);
        trial.open();
        same(0, pictures(trial.after(0), "page-leaving").size(), "a page that opens while one closes");
        same(1, pictures(trial.after(120), "pb-exit").size(), "and slides in");
        trial.rests(GREEN, "after both");
    }

    /** A Back without a swipe: on API 33 and lower it has no start, and a key names no edge. Nothing of the page moves until its change arrives. */
    private static void waitsForTheChange() {
        for (int edge : new int[]{-1, 2}) {
            var trial = new SlidingPagesTest();
            trial.open();
            trial.rests(GREEN, "open");
            if (edge >= 0) onPredictiveBackStarted(trial.canvas, edge, 0, false);
            long token = onPredictiveBackInvoked(trial.canvas);
            same(edge < 0 ? -1L : 3L, lastPredictiveBackExpectedVisit(trial.canvas), "the page that Back closes");
            trial.rests(GREEN, "pressed");
            trial.close();
            onPredictiveBackCommitSettled(trial.canvas, token, false);
            same(1, pictures(trial.after(0), "page-leaving").size(), "Back slides");
            trial.rests(RED, "closed");
        }
    }

    private static void goesAtOnce() {
        var trial = new SlidingPagesTest();
        ValueAnimator.enabled = false;
        trial.open();
        trial.rests(GREEN, "opens with animations off");
        trial.close();
        trial.rests(RED, "closes with animations off");
        ValueAnimator.enabled = true;

        trial = new SlidingPagesTest();
        trial.canvas.setWindowVisibilityForTest(4);
        trial.open();
        trial.close();
        trial.canvas.setWindowVisibilityForTest(0);
        same(false, trial.canvas.getPredictiveBack$main().isActive(), "out of sight");

        // A finger ends the slide, and touches the page where it rests.
        trial = new SlidingPagesTest();
        trial.open();
        trial.after(100);
        cancelPredictiveBackImmediate(trial.canvas, false);
        trial.rests(GREEN, "interrupted");
    }

    /** `motion(transition="none")` cuts, and holds only for its own change. */
    private static void goesAtOnceWhenAsked() {
        var trial = new SlidingPagesTest();
        trial.page(3, GREEN);
        trial.change(true, new int[0], 2, 3);
        same(false, trial.slides(), "opens without a transition");
        trial.change(true, new int[]{3, 30}, 2);
        same(false, trial.slides(), "closes without a transition");
        trial.open();
        same(true, trial.slides(), "the next page slides");
    }

    /** A page beside a rail does not cover it on its way. */
    private static void staysInItsOutlet() {
        for (int direction : new int[]{0, FLAG_LAYOUT_RTL}) {
            var trial = new SlidingPagesTest(80, 240, direction);
            trial.open();
            trial.keepsWithin(trial.after(120), "pb-exit", "opens");
            trial.rests(GREEN, "open beside a rail");
            trial.close();
            trial.keepsWithin(trial.after(60), "page-leaving", "closes");
        }
    }

    private void keepsWithin(Canvas canvas, String label, String why) {
        var seen = across(canvas, pictures(canvas, label).get(0));
        boolean moves = seen.get(1) - seen.get(0) < 240;
        same(List.of(true, true, true), List.of(moves, seen.get(0) >= 80, seen.get(1) <= 320), why + " from and to " + seen);
    }

    /** Both pages fade over what they stand on. Neither shows behind the other. */
    private static void fadesOverTheOutlet() {
        for (int color : new int[]{0, GREEN}) {
            var trial = new SlidingPagesTest();
            trial.scene.getNodes().get(1).setBgColor(BLUE);
            trial.scene.getNodes().get(2).setBgColor(RED);
            trial.page(3, GREEN);
            trial.scene.getNodes().get(3).setBgColor(color);
            trial.change(new int[0], 2, 3);
            same(List.of(true, false), trial.behind(150), "opens");
            trial.rests(GREEN, "open");
            trial.close();
            same(List.of(true, false), trial.behind(0), "closes");
            same(List.of(true, false), trial.behind(60), "fades");
            trial.rests(RED, "closed");
        }
    }

    /** Whether the outlet shows, and whether the page beneath does. */
    private List<Boolean> behind(int later) {
        var draw = after(later);
        return List.of(shows(draw, BLUE), shows(draw, RED));
    }

    /** The picture of a page has neither its turn nor its place, and a page without a size has no picture. */
    private static void goesAtOnceWhenItIsNotInPlace() {
        for (float[] at : new float[][]{{8, 0}, {0, 45}}) {
            var trial = new SlidingPagesTest();
            trial.open();
            trial.rests(GREEN, "open");
            var turn = ByteBuffer.allocate(64).order(ByteOrder.LITTLE_ENDIAN);
            turn.putInt(0x45585446).put((byte) 3).putInt(0).putInt(1).putInt(3);
            turn.putFloat(at[0]).putFloat(0).putFloat(0).putFloat(0).putFloat(0).putFloat(at[1]).flip();
            trial.scene.getTransforms$main().applyTail(turn, trial.scene);
            trial.close();
            same(false, trial.slides(), "moved by " + at[0] + " and turned by " + at[1]);
            trial.rests(RED, "closed");
        }
        var lower = new SlidingPagesTest();
        lower.open();
        lower.rests(GREEN, "open");
        lower.scene.getNodes().get(3).setY(48);
        lower.close();
        same(false, lower.slides(), "lower than the page beneath");
        for (double width : new double[]{0, 5000}) {
            var trial = new SlidingPagesTest();
            trial.open();
            trial.rests(GREEN, "open");
            trial.scene.getNodes().get(3).setLayoutSample$main(new double[]{0, 0, width, 700});
            trial.close();
            same(false, trial.slides(), "shown " + width + " wide");
        }
    }

    /** The host calls this instead of showing a change that it could not apply. */
    private static void forgetsAPageWhoseChangeFailed() {
        var trial = new SlidingPagesTest();
        trial.open();
        trial.rests(GREEN, "open");
        keepLeavingPage(trial.canvas, new int[]{3, 30});
        cancelPredictiveBackImmediate(trial.canvas, false);
        onPredictiveBackStarted(trial.canvas, 0, 0, false);
        same(0, pictures(trial.after(0), "page-leaving").size(), "a swipe after a failed change");
        cancelPredictiveBackImmediate(trial.canvas, true);
        trial.scene.getNodes().remove(3);
        trial.scene.getNodes().remove(30);
        trial.change(new int[0], 2);
        same(false, trial.slides(), "the scene that replaces a failed change");
    }

    /** Nothing draws while it cannot be seen. */
    private static void drawsOnePageAtATime() {
        var trial = new SlidingPagesTest();
        trial.open();
        same(0, pictures(trial.after(0), "pb-exit").size(), "the new page waits");
        same(255, layer(trial.after(140)), "no layer for the old page");
        trial.rests(GREEN, "open");
        trial.close();
        same(255, layer(trial.after(0)), "no layer for the page beneath");
    }

    /** A shared element flies between the pages, so they stay where they are. */
    private static void leavesTheWayToASharedElement() {
        var trial = new SlidingPagesTest();
        trial.scene.getShared$main().setView(trial.canvas);
        trial.name(20, "card");
        trial.change(new int[0], 2);
        trial.page(3, GREEN);
        trial.card(3, "card");
        trial.change(new int[0], 2, 3);
        same(List.of(true, false), List.of(trial.flies(), trial.slides()), "opens with a shared element");

        // The element flies also when it changes while the page is on its way.
        trial = new SlidingPagesTest();
        trial.scene.getShared$main().setView(trial.canvas);
        trial.page(3, GREEN);
        trial.name(30, "card");
        trial.change(new int[0], 2, 3);
        trial.after(120);
        same(List.of(false, true), List.of(trial.flies(), trial.slides()), "slides");
        trial.card(3, "card");
        trial.change(new int[0], 2, 3);
        same(List.of(true, false), List.of(trial.flies(), trial.slides()), "flies on the way");
    }

    static void run() {
        opens();
        closes();
        turnsRoundOnTheWay();
        waitsForTheChange();
        goesAtOnce();
        goesAtOnceWhenAsked();
        staysInItsOutlet();
        fadesOverTheOutlet();
        goesAtOnceWhenItIsNotInPlace();
        forgetsAPageWhoseChangeFailed();
        drawsOnePageAtATime();
        leavesTheWayToASharedElement();
        SystemClock.setUptimeMillisForTest(1000);
    }
}
