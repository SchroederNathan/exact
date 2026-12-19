package exact.android;

import android.content.Context;
import android.content.res.AssetManager;
import android.view.MotionEvent;
import android.view.VelocityTracker;
import exact.android.images.ImageStore;
import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.List;
import kotlin.Unit;
import static android.view.MotionEvent.*;
import static exact.android.SceneKt.*;

// Exercise hit testing, gesture arbitration, scroll reports and release on the production canvas.
final class CanvasHandoffTest {
    private final Context context = new Context();
    private final SceneState scene = new SceneState();
    private final SceneNode list = new SceneNode(3);
    private final ExactCanvasView canvas;
    private final List<Float> reports = new ArrayList<>();
    private final List<Float> moves = new ArrayList<>();
    private int presses;
    private long time;

    private CanvasHandoffTest() {
        context.getResources().getDisplayMetrics().density = 1f;
        var sheet = new SceneNode(1);
        sheet.setWidth(400);
        sheet.setHeight(700);
        sheet.setChildren(new int[]{3});
        sheet.setGestureSpec("pan scroll=handoff");
        list.setParentId(1);
        list.setKind(KIND_SCROLL);
        list.setFlags(FLAG_SCROLLS | FLAG_PRESSABLE);
        list.setWidth(400);
        list.setHeight(700);
        list.setContentHeight(1000);
        list.setQuietLo(0);
        list.setQuietHi(300);
        scene.getNodes().put(1, sheet);
        scene.getNodes().put(3, list);
        scene.setRoots(new int[]{1});
        scene.getGestureNodeIds().add(1);
        canvas = new ExactCanvasView(context, scene, new TextMeasurer(1, null, null),
                new ImageStore(), new ExactVectorRenderer(new AssetManager()), new ExactThemeState(),
                (revision, id, generation) -> { presses++; return Unit.INSTANCE; },
                (id, y) -> { reports.add(y); return Unit.INSTANCE; },
                (rev, id, gen, kind, value) -> Unit.INSTANCE,
                () -> { moves.add(list.getReportOffset()); return Unit.INSTANCE; });
        canvas.setSizeForTest(400, 700);
        canvas.syncGesturesFromScene$main();
        Native.received.clear();
        VelocityTracker.yForTest.clear();
        VelocityTracker.yForTest.put(11, -1000f);
    }

    private void send(int action, int id, int y, int other, int otherY) {
        sendAt(action, id, 80, y, other, 80, otherY);
    }

    private void sendAt(int action, int id, int x, int y, int other, int otherX, int otherY) {
        time += 20;
        var event = MotionEvent.obtain(1L, time, action, x, y, 0);
        event.setPointerIdForTest(id);
        event.setSecondForTest(other, otherX, otherY);
        if (!canvas.onTouchEvent(event)) throw new AssertionError("unhandled contact " + action);
        if (event.liveCopies != 0) throw new AssertionError("retained sample");
        event.recycle();
    }

    private void owner(int action, int y) {
        send(action, 7, y, -1, 0);
    }

    private void expect(boolean ok, String message) {
        if (!ok) throw new AssertionError(message + " scroll " + list.getScrollX() + "," + list.getScrollY()
                + " moves " + moves + " reports " + reports + " edges " + context.edgeReleases);
    }

    private void drag() {
        owner(ACTION_DOWN, 300);
        owner(ACTION_MOVE, 260);
        expect(moves.equals(List.of(40f)) && reports.isEmpty(), "quiet drag");
    }

    private void freshTap() {
        expect(presses == 0, "contact leaked a press");
        owner(ACTION_DOWN, 300);
        owner(ACTION_UP, 300);
        expect(presses == 1, "next tap");
    }

    private void settled(float at) {
        expect(reports.equals(List.of(at)) && list.getReportOffset() == at
                && context.edgeReleases == 4 && canvas.frameForTest == null, "settled once at " + at);
        canvas.onScrollReportComplete(3, false, 0, 300);
    }

    private void swappedIndices() {
        owner(ACTION_DOWN, 300);
        send(ACTION_POINTER_DOWN | (1 << 8), 7, 300, 11, 200);
        send(ACTION_MOVE, 11, 100, 7, 300);
        expect(moves.isEmpty(), "stationary owner");
        send(ACTION_MOVE, 11, 100, 7, 260);
        send(ACTION_MOVE, 7, 250, 11, 120);
        expect(moves.equals(List.of(40f, 50f)), "owner deltas");
        send(ACTION_POINTER_UP | (1 << 8), 7, 250, 11, 120);
        owner(ACTION_UP, 250);
        settled(50);
    }

    private void secondaryChanges() {
        drag();
        send(ACTION_POINTER_DOWN, 11, 100, 7, 260);
        send(ACTION_MOVE, 11, 90, 7, 293);
        send(ACTION_POINTER_UP, 11, 90, 7, 293);
        owner(ACTION_MOVE, 296);
        expect(moves.equals(List.of(40f, 7f, 4f)) && reports.isEmpty()
                && context.edgeReleases == 0, "drag survives second finger");
        owner(ACTION_UP, 296);
        settled(4);
    }

    private void retire() {
        drag();
        send(ACTION_POINTER_DOWN | (1 << 8), 7, 260, 11, 200);
        send(ACTION_POINTER_UP | (1 << 8), 11, 100, 7, 260);
    }

    private void ownerLift() {
        retire();
        settled(40);
        send(ACTION_MOVE, 11, 500, -1, 0);
        send(ACTION_UP, 11, 300, -1, 0);
        settled(40);
        freshTap();
    }

    private void ownerMissing() {
        drag();
        VelocityTracker.yForTest.put(7, -400f);
        send(ACTION_MOVE, 11, 100, -1, 0);
        settled(40);
        send(ACTION_CANCEL, 11, 100, -1, 0);
        settled(40);
        freshTap();
    }

    private void missingAtUp() {
        drag();
        VelocityTracker.yForTest.put(7, -400f);
        send(ACTION_UP, 11, 300, -1, 0);
        settled(40);
        freshTap();
    }

    private void undecidedLift() {
        owner(ACTION_DOWN, 300);
        send(ACTION_POINTER_DOWN | (1 << 8), 7, 300, 11, 300);
        send(ACTION_POINTER_UP, 7, 300, 11, 300);
        send(ACTION_UP, 11, 300, -1, 0);
        freshTap();
    }

    private void edgeRelease() {
        owner(ACTION_DOWN, 500);
        owner(ACTION_MOVE, 200);
        owner(ACTION_MOVE, 180);
        expect(context.edgePulls == 1, "bottom pull");
        send(ACTION_POINTER_DOWN | (1 << 8), 7, 180, 11, 200);
        send(ACTION_POINTER_UP, 7, 180, 11, 100);
        settled(300);
        send(ACTION_CANCEL, 11, 100, -1, 0);
        settled(300);
        freshTap();
    }

    // One mandatory destination at 100 on the observed axis.
    private void enableSnap() {
        boolean across = list.getReportsScrollX();
        scene.readSnap$main(3, 32, ByteBuffer.allocate(18).put((byte) (across ? 1 : 2)).put((byte) 1)
                .putFloat(0).putFloat(0).putFloat(0).putFloat(0).flip());
        scene.readSnap$main(4, 64, ByteBuffer.allocate(22).putInt(3)
                .put((byte) (across ? 1 : 0)).put((byte) (across ? 0 : 1))
                .putFloat(100).putFloat(100).putFloat(40).putFloat(40).flip());
    }

    private void finishFrame(float at) {
        var task = canvas.frameForTest;
        expect(task != null && reports.isEmpty(), "expected pending frame");
        canvas.frameForTest = null;
        task.run();
        settled(at);
        freshTap();
    }

    private void snapAfterCancel() {
        enableSnap();
        retire();
        send(ACTION_CANCEL, 11, 100, -1, 0);
        finishFrame(100);
    }

    private void horizontalSnap() {
        list.setContentWidth(700);
        list.setReportsScrollX(true);
        enableSnap();
        owner(ACTION_DOWN, 300);
        send(ACTION_POINTER_DOWN | (1 << 8), 7, 300, 11, 200);
        sendAt(ACTION_MOVE, 11, 90, 100, 7, 40, 300);
        expect(list.getScrollX() == 40 && list.getScrollY() == 0, "owner axis");
        sendAt(ACTION_POINTER_UP | (1 << 8), 11, 90, 100, 7, 40, 300);
        send(ACTION_CANCEL, 11, 100, -1, 0);
        finishFrame(100);
    }

    private void sheetRemovedAfterLift() {
        retire();
        scene.getGestureNodeIds().clear();
        scene.setGesturesVersion(scene.getGesturesVersion() + 1);
        canvas.syncGesturesFromScene$main();
        send(ACTION_MOVE, 11, 80, -1, 0);
        send(ACTION_CANCEL, 11, 100, -1, 0);
        settled(40);
        freshTap();
    }

    private void flingAfterLift() {
        VelocityTracker.yForTest.put(7, -400f);
        retire();
        send(ACTION_UP, 11, 100, -1, 0);
        finishFrame(140); // 40 + 400/4, from the owner's velocity alone.
    }

    private void sheetTakeover() {
        enableSnap();
        drag();
        owner(ACTION_MOVE, 300);
        owner(ACTION_MOVE, 320);
        settled(0);
        owner(ACTION_CANCEL, 320);
        settled(0);
        freshTap();
    }

    private void cancelledDrag() {
        enableSnap();
        drag();
        owner(ACTION_CANCEL, 260);
        settled(40);
        freshTap();
    }

    static void run() {
        new CanvasHandoffTest().swappedIndices();
        new CanvasHandoffTest().secondaryChanges();
        new CanvasHandoffTest().ownerLift();
        new CanvasHandoffTest().ownerMissing();
        new CanvasHandoffTest().missingAtUp();
        new CanvasHandoffTest().undecidedLift();
        new CanvasHandoffTest().edgeRelease();
        new CanvasHandoffTest().snapAfterCancel();
        new CanvasHandoffTest().horizontalSnap();
        new CanvasHandoffTest().sheetRemovedAfterLift();
        new CanvasHandoffTest().flingAfterLift();
        new CanvasHandoffTest().sheetTakeover();
        new CanvasHandoffTest().cancelledDrag();
        VelocityTracker.yForTest.clear();
        System.out.println("CanvasHandoffTest passed");
    }
}
