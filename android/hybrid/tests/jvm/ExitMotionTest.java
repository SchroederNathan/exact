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
import java.util.List;
import kotlin.Unit;
import static exact.android.SceneKt.*;

// Elements that leave with `-exact-exit-animation` on the production canvas. One dp is one pixel.
final class ExitMotionTest {
    private static final int RED = 0xffff0000;
    private static final int GREEN = 0xff00ff00;
    private final SceneState scene = new SceneState();
    private final ExactCanvasView canvas;

    /** A page with a panel (2) at (20, 30). It holds a red box (3) at (10, 10) and a green one (4). */
    private ExitMotionTest() {
        node(1, 0, 0, 0, 400, 700).setChildren(new int[]{2});
        node(2, 1, 20, 30, 200, 100).setChildren(new int[]{3, 4});
        node(3, 2, 10, 10, 50, 20).setBgColor(RED);
        scene.getNodes().get(3).setOpacity(0.8f);
        node(4, 2, 10, 40, 50, 20).setBgColor(GREEN);
        scene.setRoots(new int[]{1});
        canvas = canvas(1);
        scene.getExits$main().setView(canvas);
        SystemClock.setUptimeMillisForTest(1000);
    }

    private ExactCanvasView canvas(float density) {
        var context = new Context();
        context.getResources().getDisplayMetrics().density = density;
        var canvas = new ExactCanvasView(context, scene, new TextMeasurer(1, null, null),
                new ImageStore(), new ExactVectorRenderer(new AssetManager()), new ExactThemeState(),
                (revision, id, generation) -> Unit.INSTANCE, (id, y) -> Unit.INSTANCE,
                (revision, id, generation, kind, value) -> Unit.INSTANCE, () -> Unit.INSTANCE);
        canvas.setSizeForTest(400, 700);
        return canvas;
    }

    private SceneNode node(int id, int parent, float x, float y, float width, float height) {
        var node = new SceneNode(id);
        node.setParentId(parent);
        node.setKind(KIND_BOX);
        node.setX(x);
        node.setY(y);
        node.setWidth(width);
        node.setHeight(height);
        scene.getNodes().put(id, node);
        return node;
    }

    /** Take `gone` out of `parent`. The first one plays an exit of two steps. */
    private void remove(int parent, int[] children, int... gone) {
        var buf = ByteBuffer.allocate(256).order(ByteOrder.LITTLE_ENDIAN);
        byte[] looks = "5 7 0.5 0.6 30 0.4;9 9 0 0 0 0".getBytes();
        buf.putLong(2).putInt(0).put((byte) 3).putInt(1).putInt(gone[0]).putInt(looks.length).put(looks);
        buf.putInt(1).putInt(1).putInt(gone.length);
        for (int id : gone) buf.putInt(id);
        buf.putInt(0).putInt(1).putInt(parent).put((byte) MASK_CHILDREN).putInt(children.length);
        for (int id : children) buf.putInt(id);
        for (int i = 0; i < 4; i++) buf.putInt(0);
        scene.applyDelta(java.util.Arrays.copyOf(buf.array(), buf.position()));
    }

    /** What is drawn after so many milliseconds. */
    private Canvas at(int later) {
        SystemClock.setUptimeMillisForTest(1000 + later);
        var draw = new Canvas();
        canvas.draw(draw);
        return draw;
    }

    private static List<RenderNode> pictures(Canvas canvas) {
        return canvas.drawn.keySet().stream().filter(node -> node.label.equals("exit")).toList();
    }

    private static void same(Object expected, Object actual, String why) {
        if (!expected.equals(actual)) throw new AssertionError(why + ": expected " + expected + ", got " + actual);
    }

    private static int find(Canvas canvas, int color) {
        for (int i = 0; i < canvas.ops.size(); i++) if (canvas.ops.get(i).color == color) return i;
        return -1;
    }

    private void gone(int later, String why) {
        same(0, pictures(at(later)).size(), why);
        same(0, ExitNative.live, why + ", and nothing is kept");
        same(false, scene.getGestureAncestors().contains(2), why + ", and its container is recorded again");
    }

    private static void playsOverItsSiblings() {
        var trial = new ExitMotionTest();
        trial.remove(2, new int[]{4}, 3);
        same("[50.0, 20.0, 0.0, 0.0, 1.0, 1.0, 0.0, " + (double) 0.8f + "]", ExitNative.started, "starts as it was");
        var draw = trial.at(0);
        var picture = pictures(draw).get(0);
        int before = draw.drawn.get(picture);
        same(true, find(draw, GREEN) >= 0 && find(draw, GREEN) < before, "over its sibling");
        var place = draw.ops.get(before - 1);
        same(List.of("translate", 10f - 32, 10f - 32), List.of(place.op, place.l, place.t), "where it was");
        same(true, find(picture.recorded, RED) >= 0, "holds the element");
        same(false, picture.recorded.ops.stream().anyMatch(op -> op.op.startsWith("saveLayer")), "its opacity once");
        same(0.8f, picture.alpha, "with its opacity");
        same(picture, pictures(trial.at(100)).get(0), "one picture for all frames");
        same(List.of(5f, 7f, 0.5f, 0.6f, 30f, 0.4f),
            List.of(picture.x, picture.y, picture.scaleX, picture.scaleY, picture.rotation, picture.alpha), "on its way");
        trial.gone(300, "the exit is over");
    }

    private static void leavesAnEmptyContainer() {
        var trial = new ExitMotionTest();
        trial.remove(2, new int[0], 3, 4);
        var panel = trial.scene.getNodes().get(2);
        panel.setWidth(0);
        panel.setHeight(0);
        same(1, pictures(trial.at(0)).size(), "the last element of a panel that has closed up");
        trial.gone(300, "over in the empty panel");
    }

    private static void drawsAScrollerAnew() {
        var trial = new ExitMotionTest();
        var list = trial.scene.getNodes().get(3);
        list.setKind(KIND_SCROLL);
        list.setFlags(FLAG_SCROLLS);
        list.setChildren(new int[]{5});
        trial.node(5, 3, 0, 0, 50, 20).setChildren(new int[]{6});
        trial.node(6, 5, 0, 0, 50, 20).setBgColor(GREEN);
        trial.at(0);
        trial.remove(2, new int[]{4}, 3, 5, 6);
        var recorded = pictures(trial.at(0)).get(0).recorded;
        same(true, find(recorded, GREEN) >= 0 && recorded.drawn.isEmpty(), "nothing that lacks a copy of its fields");
        trial.gone(300, "the scroller");
    }

    private static void isDrawnByItsDialog() {
        var trial = new ExitMotionTest();
        var sheet = trial.canvas(2);
        trial.scene.getExits$main().setSheet(node -> node.getId() == 3 ? sheet : null);
        trial.remove(2, new int[]{4}, 3);
        var place = pictures(trial.at(0)).get(0).recorded.ops.get(0);
        same(List.of("translate", 64f, 64f), List.of(place.op, place.l, place.t), "the canvas of the dialog");
        trial.gone(300, "in a dialog");
    }

    private static void goesAtOnce() {
        var trial = new ExitMotionTest();
        ValueAnimator.enabled = false;
        trial.remove(2, new int[]{4}, 3);
        trial.gone(0, "animations are off");
        ValueAnimator.enabled = true;

        trial = new ExitMotionTest();
        trial.remove(2, new int[]{4}, 3);
        same(1, pictures(trial.at(0)).size(), "plays");
        ValueAnimator.enabled = false;
        trial.gone(100, "animations are off on the way");
        ValueAnimator.enabled = true;

        trial = new ExitMotionTest();
        var list = trial.scene.getNodes().get(2);
        list.setKind(KIND_SCROLL);
        list.setFlags(FLAG_SCROLLS);
        list.setScrollY(40);
        trial.remove(2, new int[]{4}, 3);
        trial.gone(0, "a row that has scrolled away");

        trial = new ExitMotionTest();
        trial.remove(2, new int[]{4}, 3);
        trial.remove(1, new int[0], 2, 4);
        same(1, pictures(trial.at(100)).size(), "its container leaves too, with an exit of its own");
        same(1, ExitNative.live, "only the container plays");
        trial.gone(300, "the container");

        trial = new ExitMotionTest();
        trial.remove(2, new int[]{4}, 3);
        trial.node(3, 2, 10, 10, 50, 20);
        trial.scene.applyDelta(java.util.Arrays.copyOf(ByteBuffer.allocate(64).order(ByteOrder.LITTLE_ENDIAN)
            .putLong(3).putInt(0).put((byte) 0).putInt(1).putInt(1).array(), 13 + 8 + 7 * 4));
        trial.gone(100, "the element is back");
    }

    static void run() {
        playsOverItsSiblings();
        leavesAnEmptyContainer();
        drawsAScrollerAnew();
        isDrawnByItsDialog();
        goesAtOnce();
        SystemClock.setUptimeMillisForTest(1000);
    }
}
