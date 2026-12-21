package exact.android;

import android.animation.ValueAnimator;
import android.content.Context;
import android.content.res.AssetManager;
import android.graphics.Canvas;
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
    private static final class FrameContext extends Context implements android.widget.OverScroller.Frames {
        boolean halfway;
        public boolean halfway() { return halfway; }
    }

    private final FrameContext context = new FrameContext();
    private final SceneState scene = new SceneState();
    private final SceneNode list = new SceneNode(3);
    private final ExactCanvasView canvas;
    private final List<Float> reports = new ArrayList<>();
    private final List<Float> moves = new ArrayList<>();
    private final List<Integer> listeners = new ArrayList<>();
    private final List<Integer> commits = new ArrayList<>();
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
                (id, y) -> { listeners.add(id); reports.add(y); return Unit.INSTANCE; },
                (rev, id, gen, kind, value) -> { commits.add(kind); return Unit.INSTANCE; },
                () -> { moves.add(list.getReportOffset()); return Unit.INSTANCE; });
        canvas.setSizeForTest(400, 700);
        canvas.syncGesturesFromScene$main();
        Native.received.clear();
        VelocityTracker.yForTest.clear();
        VelocityTracker.yForTest.put(11, -1000f);
    }

    private void send(int action, int id, int y, int other, int otherY) {
        sendAt(action, id, 80, y, other, 80, otherY, 0);
    }

    private void cancelPointer(int index, int id, int y, int other, int otherY) {
        sendAt(ACTION_POINTER_UP | (index << 8), id, 80, y, other, 80, otherY, FLAG_CANCELED);
    }

    private void sendAt(int action, int id, int x, int y, int other, int otherX, int otherY, int flags) {
        time += 20;
        var event = MotionEvent.obtain(1L, time, action, x, y, 0);
        event.setFlagsForTest(flags);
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
        // The first 16 px clear touch slop. The remaining 40 scroll the list.
        owner(ACTION_DOWN, 316);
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
        owner(ACTION_DOWN, 316);
        send(ACTION_POINTER_DOWN | (1 << 8), 7, 316, 11, 200);
        send(ACTION_MOVE, 11, 100, 7, 316);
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

    private void pullBottom() {
        owner(ACTION_DOWN, 516);
        owner(ACTION_MOVE, 200);
        owner(ACTION_MOVE, 180);
        expect(context.edgePulls == 1, "bottom pull");
    }

    private void listRemovedBeforeSheet() {
        pullBottom();
        scene.getNodes().remove(3);
        canvas.onSceneUpdated();
        expect(context.edgeReleases == 4 && reports.isEmpty(), "release lost scroll owner");
        registerSheet(false);
        owner(ACTION_UP, 180);
        expect(context.edgeReleases == 4 && reports.isEmpty(), "skip obsolete offset");
    }

    private void hiddenBeforeSlop(BeforeSlop change, boolean sheet) {
        if (sheet) canvas.gestureTransform$main(1).setTy(50);
        else registerSheet(false);
        owner(ACTION_DOWN, 316);
        owner(ACTION_MOVE, 312);
        change.interrupt(canvas, list, scene.getNodes().get(1));
        owner(ACTION_MOVE, 260);
        owner(ACTION_UP, 260);
        if (change == BeforeSlop.VISIBLE) {
            expect(list.getScrollY() == 40 && moves.equals(List.of(40f)) && reports.equals(List.of(40f)),
                    "partial opacity cancelled a visible list");
            return;
        }
        expect(list.getScrollY() == 0 && moves.isEmpty() && reports.isEmpty(),
                "a hidden list resumed the old finger before slop " + change);
        if (sheet) expect(Native.received.equals(List.of("7:0:-34", "7:1:-38", "7:1:-90", "7:2:-90")),
                "the sheet lost its contact " + Native.received);
        freshTap();
        drag();
        owner(ACTION_UP, 260);
    }

    private void topListRetiresBeforeSlop(boolean remove) {
        owner(ACTION_DOWN, 300);
        expect(Native.received.equals(List.of("7:0:-50")), "missing undecided sheet contact");
        if (remove) scene.getNodes().remove(3);
        else list.setInputToken$main(null);
        canvas.onSceneUpdated();
        var retired = List.copyOf(Native.received);
        owner(ACTION_MOVE, 250);
        owner(ACTION_MOVE, 370);
        owner(ACTION_UP, 370);
        expect(Native.received.equals(retired), "retired list restarted the sheet " + Native.received);
        expect(retired.size() == 2 && retired.get(1).startsWith("7:3:"), "expected one cancellation " + retired);
        expect(moves.isEmpty() && reports.isEmpty(), "obsolete list scrolled");
        if (remove) scene.getNodes().put(3, list);
        freshTap();
    }

    private void sheetKeepsClaimAfterRetirement() {
        owner(ACTION_DOWN, 300);
        owner(ACTION_MOVE, 340);
        list.setInputToken$main(null);
        canvas.onSceneUpdated();
        owner(ACTION_MOVE, 365);
        owner(ACTION_UP, 365);
        expect(Native.received.equals(List.of("7:0:-50", "7:1:-10", "7:1:15", "7:2:15")),
                "list renewal cancelled the claimed sheet " + Native.received);
        freshTap();
    }

    private void listRenewedBeforeFirstMove() {
        list.setScrollY(80);
        owner(ACTION_DOWN, 316);
        var sent = List.copyOf(Native.received);
        list.setInputToken$main(null);
        list.setScrollY(0);
        canvas.onSceneUpdated();
        owner(ACTION_MOVE, 430);
        owner(ACTION_UP, 430);
        expect(Native.received.equals(sent), "renewal before slop started a sheet drag");
        expect(moves.isEmpty() && reports.isEmpty(), "renewal reported a drag before slop");
        freshTap();
    }

    private void rejectedNativeRestart() {
        registerSheet(false);
        scene.setTrackNativeViews(true);
        var child = new SceneNode(4);
        child.setParentId(3);
        child.setKind(KIND_NATIVE_VIEW);
        child.setWidth(400);
        child.setHeight(700);
        scene.getNodes().put(4, child);
        list.setChildren(new int[]{4});
        var down = MotionEvent.obtain(1, 1, ACTION_DOWN, 80, 316, 0);
        var move = MotionEvent.obtain(1, 21, ACTION_MOVE, 80, 260, 0);
        try {
            expect(canvas.dispatchNativeViewHandoffTouch$main(4, down), "first native contact");
            expect(canvas.dispatchNativeViewHandoffTouch$main(4, move), "first native move");
            expect(moves.equals(List.of(40f)) && reports.isEmpty(), "missing quiet native drag");
            child.setY(400);
            expect(!canvas.dispatchNativeViewHandoffTouch$main(4, down), "moved child accepted restart");
        } finally {
            move.recycle();
            down.recycle();
        }
        settled(40);
        freshTap();
    }

    private void retiredListDoesNotRestartSheet() {
        pullBottom();
        var sent = List.copyOf(Native.received);
        // A renewed list can keep its numeric id and generation.
        list.setInputToken$main(null);
        list.setScrollY(0);
        canvas.onSceneUpdated();
        owner(ACTION_MOVE, 220);
        owner(ACTION_CANCEL, 220);
        expect(Native.received.equals(sent), "retired contact restarted sheet");
        expect(context.edgeReleases == 4 && reports.isEmpty(), "retired drag settled twice");
        freshTap();
    }

    private void edgeRelease() {
        pullBottom();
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

    private void sheetOverCoveredPage() {
        registerSheet(false);
        var page = new SceneNode(4);
        page.setFlags(FLAG_COVERED);
        page.setChildren(new int[]{1});
        scene.getNodes().put(4, page);
        scene.setRoots(new int[]{4});
        var sheet = scene.getNodes().get(1);
        sheet.setParentId(4);
        sheet.setFlags(FLAG_DIALOG_ROOT);
        canvas.setRenderRootOverride(1);
        drag();
        sheet.setFlags(FLAG_DIALOG_ROOT | FLAG_COVERED);
        canvas.onSceneUpdated();
        owner(ACTION_MOVE, 220);
        owner(ACTION_UP, 220);
        expect(list.getScrollY() == 40 && moves.equals(List.of(40f)),
                "a covered sheet kept scrolling");
    }

    private void horizontalSnap() {
        list.setContentWidth(700);
        list.setReportsScrollX(true);
        enableSnap();
        owner(ACTION_DOWN, 300);
        send(ACTION_POINTER_DOWN | (1 << 8), 7, 300, 11, 200);
        sendAt(ACTION_MOVE, 11, 90, 100, 7, 24, 300, 0);
        expect(list.getScrollX() == 40 && list.getScrollY() == 0, "owner axis");
        sendAt(ACTION_POINTER_UP | (1 << 8), 11, 90, 100, 7, 24, 300, 0);
        send(ACTION_CANCEL, 11, 100, -1, 0);
        finishFrame(100);
    }

    static CanvasContactTest contact() {
        var f = new CanvasHandoffTest();
        f.registerSheet(false);
        return new CanvasContactTest(f.canvas, f.scene, f.list, f.reports, f::halfway);
    }

    private void registerSheet(boolean present) {
        if (present) scene.getGestureNodeIds().add(1);
        else scene.getGestureNodeIds().clear();
        scene.setGesturesVersion(scene.getGesturesVersion() + 1);
        canvas.syncGesturesFromScene$main();
    }

    private void sheetRemovedBeforeLift() {
        drag();
        send(ACTION_POINTER_DOWN, 11, 100, 7, 260);
        registerSheet(false);
        send(ACTION_MOVE, 11, 100, 7, 260);
        expect(moves.equals(List.of(40f)), "stationary owner after removal");
        send(ACTION_POINTER_UP | (1 << 8), 11, 100, 7, 260);
        settled(40);
        send(ACTION_MOVE, 11, 20, -1, 0);
        send(ACTION_UP, 11, 20, -1, 0);
        settled(40);
        freshTap();
    }

    private void sheetReplacedDuringDrag() {
        enableSnap();
        drag();
        send(ACTION_POINTER_DOWN, 11, 100, 7, 260);
        registerSheet(false);
        registerSheet(true);
        send(ACTION_POINTER_UP | (1 << 8), 11, 100, 7, 260);
        settled(40);
        send(ACTION_MOVE, 11, 60, -1, 0);
        send(ACTION_CANCEL, 11, 60, -1, 0);
        settled(40);
        // Sheet coordinates are relative to its center at y=350.
        expect(Native.received.equals(List.of("7:0:-34", "7:3:-90")),
                "duplicate sheet input " + Native.received);
        freshTap();
    }

    private void interruptedAfterRemoval() {
        drag();
        registerSheet(false);
        settled(40);
        // A new DOWN can replace the old stream without a final UP.
        freshTap();
        settled(40);
    }

    private void sheetRemovedWithScrollWrite() {
        drag();
        scene.setRevision(scene.getRevision() + 1);
        SceneMetadataKt.readScrollRequest(scene, list, 8, ByteBuffer.allocate(4).putFloat(120).flip());
        list.setScrollY(120);
        registerSheet(false);
        canvas.onSceneUpdated();
        owner(ACTION_UP, 260);
        expect(reports.isEmpty() && list.getScrollY() == 120 && context.edgeReleases == 4,
                "authored offset reported as a user drag");
        freshTap();
    }

    private void sheetRemovedWithOtherAxisWrite() {
        list.setContentWidth(700);
        drag();
        scene.setRevision(scene.getRevision() + 1);
        SceneMetadataKt.readScrollRequest(scene, list, 4, ByteBuffer.allocate(4).putFloat(120).flip());
        list.setScrollX(120);
        registerSheet(false);
        canvas.onSceneUpdated();
        owner(ACTION_CANCEL, 260);
        settled(40);
        freshTap();
    }

    private void sheetRemovedDuringPress() {
        owner(ACTION_DOWN, 300);
        registerSheet(false);
        owner(ACTION_UP, 300);
        freshTap();
    }

    private void unrelatedSyncDuringDrag() {
        drag();
        send(ACTION_POINTER_DOWN, 11, 100, 7, 260);
        registerSheet(true);
        send(ACTION_MOVE, 11, 50, 7, 240);
        expect(moves.equals(List.of(40f, 60f)) && reports.isEmpty(), "unchanged sheet");
        send(ACTION_POINTER_UP | (1 << 8), 11, 50, 7, 240);
        send(ACTION_UP, 11, 50, -1, 0);
        settled(60);
        freshTap();
    }

    private void sheetRemovedDuringSnap() {
        enableSnap();
        retire();
        registerSheet(false);
        send(ACTION_CANCEL, 11, 100, -1, 0);
        finishFrame(100);
    }

    private void sheetRemovedAfterLift() {
        retire();
        registerSheet(false);
        send(ACTION_MOVE, 11, 80, -1, 0);
        send(ACTION_CANCEL, 11, 100, -1, 0);
        settled(40);
        freshTap();
    }

    private void hiddenPlacementFling(boolean cover) {
        var sent = new ArrayList<ListReport>();
        mountList(sent);
        VelocityTracker.yForTest.put(7, -400f);
        retire();
        send(ACTION_UP, 11, 100, -1, 0);
        var frame = canvas.frameForTest;
        scene.setRevision(scene.getRevision() + 1);
        publishList(false, true);
        expect(frame != null && list.getScrollY() == 40 && sent.stream().noneMatch(
                r -> r.getCompleted() || Integer.valueOf(7).equals(r.getSequence())),
                "the correction must wait for the fling " + sent);

        var route = scene.getNodes().get(1);
        if (cover) route.setFlags(route.getFlags() | FLAG_COVERED);
        else list.setInert(true);
        canvas.onSceneUpdated();
        var epochs = sent.stream().filter(r -> Integer.valueOf(0).equals(r.getSequence()))
                .map(ListReport::getEpoch).toList();
        var ends = sent.stream().filter(ListReport::getCompleted).map(ListReport::getOffset).toList();
        expect(epochs.equals(List.of(1, 1)) && ends.equals(List.of(40f)) && canvas.frameForTest == null,
                "the hidden list must settle once before the next frame " + sent);
        var answers = sent.stream().filter(r -> Integer.valueOf(7).equals(r.getSequence())).toList();
        expect(answers.size() == 1 && !answers.get(0).getCancelled() && answers.get(0).getRun() == 11
                && answers.get(0).getApplied() == 12f && answers.get(0).getOffset() == 52f
                && list.getScrollY() == 52f, "lost or repeated correction " + sent);

        var settled = List.copyOf(sent);
        route.setFlags(route.getFlags() & ~FLAG_COVERED);
        list.setInert(false);
        canvas.onSceneUpdated();
        frame.run();
        expect(sent.equals(settled) && reports.isEmpty() && list.getScrollY() == 52f
                && moves.equals(List.of(40f)) && canvas.frameForTest == null, "late frame moved the list " + sent);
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

    private void cancelledOwnerSnap() {
        enableSnap();
        drag();
        send(ACTION_POINTER_DOWN, 11, 100, 7, 260);
        cancelPointer(1, 11, 100, 7, 260);
        expect(canvas.frameForTest == null, "cancelled owner started a snap");
        settled(40);
        send(ACTION_MOVE, 11, 70, -1, 0);
        send(ACTION_UP, 11, 70, -1, 0);
        settled(40);
        freshTap();
    }

    private void cancelledOwnerFling() {
        VelocityTracker.yForTest.put(7, -400f);
        drag();
        send(ACTION_POINTER_DOWN | (1 << 8), 7, 260, 11, 100);
        cancelPointer(0, 7, 260, 11, 100);
        expect(canvas.frameForTest == null, "cancelled owner started a fling");
        settled(40);
        send(ACTION_CANCEL, 11, 100, -1, 0);
        settled(40);
        freshTap();
    }

    private void cancelledSecondary() {
        VelocityTracker.yForTest.put(7, -400f);
        drag();
        send(ACTION_POINTER_DOWN, 11, 100, 7, 260);
        cancelPointer(0, 11, 100, 7, 260);
        owner(ACTION_MOVE, 250);
        expect(moves.equals(List.of(40f, 50f)) && reports.isEmpty(), "owner drag after secondary cancel");
        owner(ACTION_UP, 250);
        finishFrame(150);
    }

    private void cancelledSheetOwner() {
        owner(ACTION_DOWN, 300);
        owner(ACTION_MOVE, 340);
        send(ACTION_POINTER_DOWN, 11, 100, 7, 340);
        cancelPointer(1, 11, 100, 7, 345);
        send(ACTION_MOVE, 11, 70, -1, 0);
        send(ACTION_UP, 11, 70, -1, 0);
        expect(Native.received.equals(List.of("7:0:-50", "7:1:-10", "7:3:-5")),
                "expected sheet cancellation, got " + Native.received);
        freshTap();
    }

    private void cancelledDrag() {
        enableSnap();
        drag();
        owner(ACTION_CANCEL, 260);
        settled(40);
        freshTap();
    }

    private void catchPlacementFling() {
        var sent = new ArrayList<ListReport>();
        mountList(sent);
        list.setQuietHi(10f);
        VelocityTracker.yForTest.put(7, -400f);
        drag();
        owner(ACTION_UP, 260);
        expect(canvas.frameForTest != null, "expected a placement fling");
        owner(ACTION_DOWN, 220);
        expect(canvas.frameForTest == null, "a tap did not catch the fling");
        var epochs = sent.stream().filter(r -> r.getSequence() != null).map(ListReport::getEpoch).toList();
        expect(epochs.equals(List.of(1, 1)), "stopping a fling reopened placement " + sent);
        expect(sent.stream().filter(ListReport::getCompleted).count() == 1, "settled twice " + sent);
        owner(ACTION_CANCEL, 220);
    }

    private void expectClaimedScroll(boolean windowed, List<ListReport> sent) {
        var ends = sent.stream().filter(ListReport::getCompleted).map(ListReport::getOffset).toList();
        expect(context.edgeReleases == 4 && canvas.frameForTest == null
                && ends.equals(windowed ? List.of(40f) : List.of())
                && reports.equals(windowed ? List.of() : List.of(40f)),
                "claimed gesture must settle the drag once " + sent);
    }

    private enum FlingChange { INERT, TRANSPARENT, HIDDEN_PARENT, NO_SCROLL, VISIBLE }

    private void flingWithReportInFlight(FlingChange change) {
        list.setQuietHi(30);
        VelocityTracker.yForTest.put(7, -400f);
        owner(ACTION_DOWN, 316);
        owner(ACTION_MOVE, 260);
        owner(ACTION_MOVE, 240);
        owner(ACTION_UP, 240);
        var frame = canvas.frameForTest;
        expect(frame != null && moves.equals(List.of(40f, 60f)) && reports.equals(List.of(40f)),
                "expected a fling with its second sample deferred");
        if (change != FlingChange.INERT) {
            halfway();
            expect(list.getScrollY() > 60 && reports.equals(List.of(40f)) && canvas.frameForTest == frame,
                    "the fling must advance while its first report is in flight");
        }
        float held = list.getScrollY();
        var parent = scene.getNodes().get(1);
        switch (change) {
            case INERT -> list.setInert(true);
            case TRANSPARENT -> list.setOpacity(0);
            case HIDDEN_PARENT -> parent.setOpacity(0);
            case NO_SCROLL -> list.setFlags(FLAG_PRESSABLE);
            case VISIBLE -> parent.setOpacity(0.5f);
        }
        canvas.onSceneUpdated();
        boolean visible = change == FlingChange.VISIBLE;
        expect(canvas.frameForTest == (visible ? frame : null), "wrong fling lifetime " + change);
        list.setInert(false);
        list.setOpacity(1);
        parent.setOpacity(1);
        list.setFlags(FLAG_SCROLLS | FLAG_PRESSABLE);
        canvas.onSceneUpdated();
        frame.run();
        canvas.onScrollReportComplete(3, false, 0, 300);
        expect(reports.equals(visible ? List.of(40f, 160f) : List.of(40f)) &&
                list.getScrollY() == (visible ? 160f : held) && canvas.frameForTest == null,
                "wrong deferred fling sample after " + change);
        freshTap();
    }

    private void directGestureWithReportInFlight() {
        scene.getNodes().get(1).setGestureSpec("pan");
        registerSheet(true);
        list.setQuietHi(30);
        owner(ACTION_DOWN, 316);
        owner(ACTION_MOVE, 260);
        owner(ACTION_MOVE, 240);
        expect(moves.equals(List.of(40f, 60f)) && reports.equals(List.of(40f)), "pending second sample");
        send(ACTION_POINTER_DOWN | (1 << 8), 7, 240, 11, 240);
        expect(context.edgeReleases == 4 && reports.equals(List.of(40f)), "claim while report is pending");
        canvas.onScrollReportComplete(3, false, 0, 300);
        expect(reports.equals(List.of(40f, 60f)), "claim lost the final offset inside the new quiet interval");
        canvas.onScrollReportComplete(3, false, 0, 300);
        send(ACTION_POINTER_UP | (1 << 8), 7, 240, 11, 240);
        owner(ACTION_UP, 240);
        expect(context.edgeReleases == 4 && canvas.frameForTest == null && reports.equals(List.of(40f, 60f)),
                "duplicate settlement after claim");
    }

    private void directGestureTakesScroll(boolean windowed) {
        scene.getNodes().get(1).setGestureSpec("pan");
        registerSheet(true);
        var sent = new ArrayList<ListReport>();
        if (windowed) mountList(sent);
        drag();
        expect(context.edgeReleases == 0 && sent.stream().noneMatch(ListReport::getCompleted), "premature rest");
        send(ACTION_POINTER_DOWN | (1 << 8), 7, 260, 11, 260);
        expectClaimedScroll(windowed, sent);
        if (!windowed) canvas.onScrollReportComplete(3, false, 0, 300);
        send(ACTION_POINTER_UP | (1 << 8), 7, 260, 11, 260);
        owner(ACTION_UP, 260);
        expectClaimedScroll(windowed, sent);
    }

    private void addRevealTarget() {
        var target = new SceneNode(4);
        target.setParentId(3);
        target.setWidth(100);
        target.setHeight(32);
        target.setY(240);
        list.setChildren(new int[]{4});
        scene.getNodes().put(4, target);
    }

    private void startGlide() {
        startGlide(0);
    }

    private void startGlide(int block) {
        var batch = ByteBuffer.allocate(24).putInt(4).putInt(1).putInt(block).putInt(0).putInt(1).putInt(0);
        canvas.revealRows$main(batch.flip(), true);
        expect(canvas.frameForTest != null, "missing row glide");
    }

    private void publishList(boolean renew, boolean correct) {
        var placement = scene.getPlacements$main();
        var mounts = ByteBuffer.allocate(36).putInt(0x504c5845).putInt(1)
                .putInt(3).putInt(list.getGeneration()).putInt(correct ? 7 : 0);
        if (correct) mounts.putInt(1).putInt(1).putInt(11).putFloat(12);
        placement.read(scene, mounts.flip(), renew ? java.util.Set.of(3) : java.util.Set.of());
        placement.commit(scene);
    }

    private void expectGlide(List<ListReport> sent, float end) {
        var epochs = sent.stream().filter(r -> Integer.valueOf(0).equals(r.getSequence()))
                .map(ListReport::getEpoch).toList();
        var ends = sent.stream().filter(ListReport::getCompleted).map(ListReport::getOffset).toList();
        expect(epochs.equals(List.of(1, 1)) && ends.equals(List.of(end)) && reports.isEmpty()
                && canvas.frameForTest == null, "row glide must settle once at " + end + " " + sent);
    }

    private void catchGlideBeforeFirstFrame() {
        addRevealTarget();
        var sent = new ArrayList<ListReport>();
        mountList(sent);
        list.setQuietHi(10);
        startGlide();
        var frame = canvas.frameForTest;
        scene.setRevision(2);
        publishList(false, false);
        canvas.onSceneUpdated();
        owner(ACTION_DOWN, 220);
        owner(ACTION_UP, 220);
        frame.run();
        expect(list.getScrollY() == 65, "a late frame moved the caught list");
        expectGlide(sent, 65);
        var live = sent.stream().filter(ListReport::getLive).map(ListReport::getOffset).toList();
        expect(live.equals(List.of(65f)), "no window report for the initial placement " + sent);
    }

    private void halfway() {
        context.halfway = true;
        canvas.frameForTest.run();
        context.halfway = false;
    }

    private void glideWithCorrection(boolean cancel, boolean shifted) {
        addRevealTarget();
        list.setContentWidth(700);
        list.setScrollX(.25f);
        scene.getNodes().get(4).setX(.25f);
        var sent = new ArrayList<ListReport>();
        mountList(sent);
        list.setQuietHi(90);
        startGlide();
        halfway();
        var frame = canvas.frameForTest;
        expect(list.getScrollY() == 152 && list.getScrollX() == .25f, "wrong mid-glide sample");
        scene.setRevision(2);
        if (shifted) scene.getNodes().get(4).setY(252);
        publishList(false, true);
        canvas.onSceneUpdated();
        expect(list.getScrollY() == 152 && sent.stream().noneMatch(
                r -> r.getCompleted() || Integer.valueOf(7).equals(r.getSequence())),
                "anchor applied during a glide " + sent);
        var live = sent.stream().filter(ListReport::getLive).map(ListReport::getOffset).toList();
        expect(live.equals(List.of(152f)), "missing mid-glide window report " + sent);
        if (cancel) canvas.cancelInteraction$main();
        frame.run();
        float end = cancel ? 152 : shifted ? 252 : 240;
        expectGlide(sent, end);
        var answers = sent.stream().filter(r -> Integer.valueOf(7).equals(r.getSequence())).toList();
        float placed = cancel ? 164 : 252;
        expect(answers.size() == 1 && !answers.get(0).getCancelled() && answers.get(0).getRun() == 11
                && answers.get(0).getApplied() == 12f && answers.get(0).getOffset() == placed
                && list.getScrollY() == placed, "lost or repeated anchor correction " + sent);
        if (shifted && !cancel) {
            var observed = sent.stream().filter(r -> r.getSequence() == null && !r.getLive()).toList();
            expect(observed.size() == 1 && sent.indexOf(answers.get(0)) < sent.indexOf(observed.get(0)),
                    "answer the measured displacement before reporting its offset once " + sent);
        }
    }

    private void retiredGlide(boolean renewOwner) {
        addRevealTarget();
        var sent = new ArrayList<ListReport>();
        mountList(sent);
        startGlide();
        var frame = canvas.frameForTest;
        if (renewOwner) {
            list.setInputToken$main(null);
            list.setScrollY(0);
            sent.clear();
            scene.setRevision(2);
            publishList(true, false);
        } else {
            scene.getNodes().remove(4);
        }
        canvas.onSceneUpdated();
        frame.run();
        if (renewOwner) {
            expect(list.getScrollY() == 0 && reports.isEmpty() && canvas.frameForTest == null
                    && sent.stream().noneMatch(r -> r.getCompleted() || r.getSequence() != null),
                    "a retired glide reached the renewed owner " + sent);
        } else {
            expectGlide(sent, 65);
        }
    }

    private void horizontalGlide(boolean across) {
        addRevealTarget();
        var target = scene.getNodes().get(4);
        target.setX(240);
        target.setY(.25f);
        list.setScrollY(.25f);
        list.setContentWidth(700);
        list.setReportsScrollX(across);
        var sent = new ArrayList<ListReport>();
        mountList(sent);
        startGlide();
        halfway();
        expect(list.getScrollY() == .25f && sent.isEmpty(), "horizontal tick rounded the inactive axis " + sent);
        canvas.frameForTest.run();
        expect(list.getScrollX() == 240 && list.getScrollY() == .25f && sent.isEmpty()
                && reports.equals(across ? List.of(240f) : List.of()), "horizontal glide took placement " + sent);
    }

    private void interruptGlide(boolean across, boolean otherAxis, boolean sampled) {
        addRevealTarget();
        list.setContentWidth(700);
        list.setReportsScrollX(across);
        var target = scene.getNodes().get(4);
        target.setX(across ? 240 : 0);
        target.setY(across ? 0 : 240);
        startGlide();
        if (sampled) halfway();
        var late = canvas.frameForTest;
        expect(list.getReportOffset() == (sampled ? 120 : 0) && reports.isEmpty(), "unreported glide sample");
        boolean moveX = across != otherAxis;
        target.setX(moveX ? 80 : list.getScrollX());
        target.setY(moveX ? list.getScrollY() : 80);
        var batch = ByteBuffer.allocate(24).putInt(4).putInt(1).putLong(0).putLong(0);
        canvas.revealRows$main(batch.flip(), true);
        late.run();
        canvas.onScrollReportComplete(3, false, 0, 300);
        expect(list.getScrollX() == target.getX() && list.getScrollY() == target.getY()
                && reports.equals(sampled ? List.of(otherAxis ? 120f : 80f) : List.of()) && canvas.frameForTest == null,
                "wrong report after instant reveal across=" + across + " otherAxis=" + otherAxis);
    }

    private void catchReplacementGlide(boolean sampleReplacement) {
        addRevealTarget();
        startGlide();
        halfway();
        scene.getNodes().get(4).setY(80);
        startGlide();
        if (sampleReplacement) halfway();
        float expected = sampleReplacement ? 100 : 120;
        var late = canvas.frameForTest;
        expect(list.getScrollY() == expected && reports.isEmpty(), "premature replacement report " + reports);
        owner(ACTION_DOWN, 220);
        owner(ACTION_UP, 220);
        late.run();
        canvas.onScrollReportComplete(3, false, 0, 300);
        expect(list.getScrollY() == expected && reports.equals(List.of(expected)) && canvas.frameForTest == null,
                "caught replacement lost the displayed offset " + reports);
    }

    private void switchGlideAxis(boolean across, boolean carry, boolean advance, boolean restore) {
        addRevealTarget();
        list.setContentWidth(700);
        var row = scene.getNodes().get(4);
        row.setX(240);
        list.setReportsScrollX(across);
        if (across) list.setScrollX(200);
        else list.setScrollY(200);
        startGlide();
        if (carry) {
            halfway();
            expect(reports.isEmpty(), "old axis must still be deferred");
            startGlide();
        }
        list.setReportsScrollX(!across);
        canvas.applyAuthoredScroll$main();
        canvas.onSceneUpdated();
        if (restore) {
            list.setReportsScrollX(across);
            canvas.onSceneUpdated();
        }
        if (advance) halfway();
        float current = list.getReportOffset();
        owner(ACTION_DOWN, 220);
        owner(ACTION_UP, 220);
        canvas.onScrollReportComplete(3, false, 0, 300);
        expect(reports.equals(advance ? List.of(current) : List.of()),
                "report crossed axes, across=" + across + " carry=" + carry + " restore=" + restore);
    }

    private void promoteAfterRenewal(boolean renew) {
        var queue = new CanvasScrollReports(scene, (id, offset) -> {
            listeners.add(id);
            reports.add(offset);
            return Unit.INSTANCE;
        });
        var other = scene.getNodes().get(1);
        other.setKind(KIND_SCROLL);
        other.setFlags(FLAG_SCROLLS);
        other.setContentHeight(1000);
        other.setQuietLo(0);
        other.setQuietHi(300);
        list.setScrollY(40);
        queue.offer(list, true);
        list.setScrollY(80);
        queue.offer(list, true);
        if (renew) {
            list.setInputToken$main(null);
            list.inputIdentity$main();
        }
        queue.queueWrites(0);
        other.setScrollY(120);
        queue.offer(other, true);
        for (int i = 0; i < 3; i++) {
            queue.complete(listeners.get(listeners.size() - 1), false, 0, 300);
            queue.sendPending(0, 0);
            queue.flush(true, 0);
        }
        expect(listeners.equals(renew ? List.of(3, 1) : List.of(3, 3, 1)) &&
                reports.equals(renew ? List.of(40f, 120f) : List.of(40f, 80f, 120f)),
                "promoted a retired offset, renew=" + renew + " listeners=" + listeners);
    }

    private void clampedGlide(boolean cancel) {
        addRevealTarget();
        list.setScrollY(200);
        startGlide();
        var frame = canvas.frameForTest;
        list.setContentHeight(820);
        scene.setRevision(2);
        expect(SceneMetadataKt.applyScrollBounds(list, null, null, false), "expected a tighter range");
        canvas.applyAuthoredScroll$main();
        canvas.onSceneUpdated();
        expect(list.getScrollY() == 120 && reports.isEmpty(), "unexpected early clamp report");
        if (cancel) {
            owner(ACTION_DOWN, 220);
            owner(ACTION_UP, 220);
        }
        frame.run();
        canvas.onScrollReportComplete(3, false, 0, 120);
        expect(list.getScrollY() == 120 && reports.equals(List.of(120f)) && canvas.frameForTest == null,
                "clamped glide lost its final offset, cancel=" + cancel);
    }

    private void owedBeforeGlide(boolean authored, boolean cancel, boolean earlyAck) {
        addRevealTarget();
        var batch = ByteBuffer.allocate(72);
        if (authored) {
            var request = SceneMetadataKt.readScrollRequest(scene, list, 8, ByteBuffer.allocate(4).putFloat(120).flip());
            SceneMetadataKt.applyScrollBounds(list, null, request, false);
            canvas.applyAuthoredScroll$main();
        } else {
            // Two instant moves followed by one glide in the same EXRV publication.
            batch.putInt(4).putInt(2).putFloat(-200).putInt(0).putLong(0);
            batch.putInt(4).putInt(2).putFloat(-120).putInt(0).putLong(0);
        }
        batch.putInt(4).putInt(1).putLong(0).putInt(1).putInt(0);
        canvas.revealRows$main(batch.flip(), true);
        canvas.onSceneUpdated();
        if (earlyAck) canvas.onScrollReportComplete(3, false, 0, 300);
        expect(canvas.frameForTest != null && list.getScrollY() == 120 && reports.size() == (authored ? 0 : 1),
                "glide should defer the intermediate offset");
        var frame = canvas.frameForTest;
        if (cancel) {
            owner(ACTION_DOWN, 220);
            owner(ACTION_UP, 220);
        }
        frame.run();
        canvas.onScrollReportComplete(3, false, 0, 300);
        canvas.onScrollReportComplete(3, false, 0, 300);
        float end = cancel ? 120 : 240;
        expect(list.getScrollY() == end && reports.equals(authored ? List.of(end) : List.of(40f, end)),
                "glide replaced an outstanding report, authored=" + authored + " cancel=" + cancel);
    }

    private void realignedGlide(boolean shifted) {
        addRevealTarget();
        var row = scene.getNodes().get(4);
        row.setY(574);
        var sent = new ArrayList<ListReport>();
        mountList(sent);
        startGlide(1);
        halfway();
        expect(list.getScrollY() == 152, "expected halfway to the centered row");
        scene.setRevision(2);
        if (shifted) row.setY(586);
        // A resize can change the alignment by exactly the outstanding displacement.
        row.setHeight(shifted ? 40 : 56);
        publishList(false, true);
        canvas.onSceneUpdated();
        canvas.frameForTest.run();
        float measured = shifted ? 256 : 252;
        float settled = shifted ? measured : measured + 12;
        var answers = sent.stream().filter(r -> Integer.valueOf(7).equals(r.getSequence())).toList();
        expect(list.getScrollY() == settled && answers.size() == 1 && answers.get(0).getApplied() == 12
                && answers.get(0).getOffset() == settled && !answers.get(0).getCancelled(),
                "alignment confused with row displacement " + list.getScrollY() + " " + sent);
        expectGlide(sent, measured);
    }

    private void elementGlide(boolean windowed) {
        addRevealTarget();
        if (windowed) mountList(new ArrayList<>());
        startGlide();
        expect(list.getScrollY() == (windowed ? 65f : 0f), "initial reveal offset, windowed=" + windowed);
        if (!windowed) expect(moves.isEmpty(), "the element moved before its first frame");
        canvas.frameForTest.run();
        expect(list.getScrollY() == 240f, "glide destination");
    }

    private void mountList(List<ListReport> sent) {
        var placement = scene.getPlacements$main();
        placement.attach(report -> { sent.add(report); return Unit.INSTANCE; }, node -> Unit.INSTANCE);
        publishList(false, false);
        sent.clear();
    }

    private void reveal(int mode) {
        var request = ByteBuffer.allocate(28).putInt(0x314c5652).putInt(1)
                .putInt(4).putInt(scene.getNodes().get(4).getGeneration()).putInt(mode).putLong(0);
        scene.readReveals$main(request.flip());
        CanvasRevealKt.applyReveals(scene, canvas);
    }

    private FieldFocus addField() {
        var field = new SceneNode(5);
        field.setKind(KIND_FIELD);
        field.setParentId(3);
        field.setWidth(90);
        field.setHeight(40);
        field.setY(960);
        list.setChildren(new int[]{4, 5});
        scene.getNodes().put(5, field);
        return new FieldFocus(5, field.getGeneration());
    }

    private void revealFieldDuringRowGlide(boolean across) {
        addRevealTarget();
        list.setContentWidth(700);
        list.setReportsScrollX(across);
        scene.getNodes().get(4).setX(240);
        var focus = addField();
        startGlide();
        halfway();
        var late = canvas.frameForTest;
        expect(list.getReportOffset() == 120 && reports.isEmpty(), "expected an unreported glide sample");
        expect(canvas.revealField$main(focus), "field was not revealed");
        late.run();
        canvas.onScrollReportComplete(3, false, 0, 300);
        expect(list.getScrollX() == 120 && list.getScrollY() == 300 && canvas.frameForTest == null
                && reports.equals(List.of(across ? 120f : 300f)), "wrong field reveal report " + reports);
    }

    private void revealFieldDuringAnimation(boolean renewed) {
        addRevealTarget();
        var focus = addField();
        var sent = new ArrayList<ListReport>();
        mountList(sent);
        reveal(16);
        ValueAnimator.tick(.5f);
        if (renewed) {
            list.setGeneration(list.getGeneration() + 1);
            mountList(sent);
        }
        expect(canvas.revealField$main(focus), "field was not revealed");
        var ends = sent.stream().filter(ListReport::getCompleted).map(ListReport::getOffset).toList();
        expect(ends.equals(renewed ? List.of(300f) : List.of(120f, 300f)),
                "field borrowed a reveal's placement " + sent);
        if (ValueAnimator.count() != 0) ValueAnimator.tick(1f);
        expect(list.getScrollY() == 300f, "an older reveal hid the focused field");
    }

    private void horizontalRevealOutlivesY() {
        addRevealTarget();
        list.setContentWidth(800);
        scene.getNodes().get(4).setX(160);
        var sent = new ArrayList<ListReport>();
        mountList(sent);
        reveal(16);
        ValueAnimator.tick(.5f);
        expect(list.getScrollX() == 80f && list.getScrollY() == 120f, "two-axis midpoint");
        scene.retireRevealAxes$main(3, false, true);
        expect(sent.stream().filter(ListReport::getCompleted).count() == 1,
                "vertical placement waited for the horizontal animation " + sent);
        ValueAnimator.tick(1f);
        expect(list.getScrollX() == 160f && list.getScrollY() == 120f, "wrong axis retired");
        expect(sent.stream().filter(ListReport::getCompleted).count() == 1, "duplicate vertical settlement");
    }

    private void discreteScrollDoesNotJoinReveal() {
        addRevealTarget();
        var sent = new ArrayList<ListReport>();
        mountList(sent);
        reveal(16);
        list.setGeneration(list.getGeneration() + 1);
        mountList(sent);
        list.setScrollY(63f);
        scene.getPlacements$main().move(scene, list, true);
        expect(sent.stream().filter(ListReport::getCompleted).map(ListReport::getOffset).toList().equals(List.of(63f)),
                "a retired animation captured a replacement mount " + sent);
        ValueAnimator.tick(.5f);
        expect(list.getScrollY() == 63f && ValueAnimator.count() == 0, "stale animation delivered a frame");
    }

    private void prepareNestedReports() {
        addRevealTarget();
        var outer = scene.getNodes().get(1);
        outer.setKind(KIND_SCROLL);
        outer.setFlags(FLAG_SCROLLS);
        outer.setContentHeight(1400);
        outer.setQuietLo(0);
        outer.setQuietHi(700);
        list.setY(480);
    }

    private void quietReveals(boolean outstanding) {
        prepareNestedReports();
        if (outstanding) list.setQuietHi(30);
        reveal(16);
        if (outstanding) ValueAnimator.tick(0, .25f);
        ValueAnimator.tick(0, .5f);
        ValueAnimator.tick(1, .5f);
        canvas.onSceneUpdated();
        if (outstanding) canvas.onScrollReportComplete(3, false, 0, 300);
        expect(reports.equals(outstanding ? List.of(60f) : List.of()),
                "moving reveal woke a quiet owner " + outstanding + " " + reports);
        ValueAnimator.tick(0, 1f);
        canvas.onScrollReportComplete(3, false, 0, 300);
        expect(listeners.equals(outstanding ? List.of(3, 3) : List.of(3)), "inner reply woke outer");
        ValueAnimator.tick(1f);
        canvas.onScrollReportComplete(1, false, 0, 700);
        expect(reports.equals(outstanding ? List.of(60f, 240f, 480f) : List.of(240f, 480f)),
                "missing nested reveal settlement " + reports);
    }

    private void nestedReports() {
        prepareNestedReports();
        list.setQuietHi(90);
        reveal(16);
        ValueAnimator.tick(0, .5f);
        ValueAnimator.tick(0, 1f);
        ValueAnimator.tick(1f);
        expect(reports.equals(List.of(120f)), "both completions wait for the live report");
        canvas.onScrollReportComplete(3, false, 0, 300);
        canvas.onScrollReportComplete(3, false, 0, 300);
        canvas.onScrollReportComplete(1, false, 0, 700);
        expect(listeners.equals(List.of(3, 3, 1)) && reports.equals(List.of(120f, 240f, 480f)),
                "nested completions lost or repeated " + listeners);
    }

    private void nestedReveals(boolean replace) {
        addRevealTarget();
        var outer = scene.getNodes().get(1);
        outer.setKind(KIND_SCROLL);
        outer.setFlags(FLAG_SCROLLS);
        outer.setContentHeight(1400);
        list.setY(480);
        reveal(16);
        expect(ValueAnimator.count() == 2,
                "nested reveal needs two motions");
        ValueAnimator.tick(0, .5f);
        ValueAnimator.tick(1, .25f);
        expect(list.getScrollY() == 120f && outer.getScrollY() == 120f, "incorrect nested reveal");
        if (replace) {
            // A target directly under the outer list supersedes only its animator.
            var next = new SceneNode(5);
            next.setParentId(1);
            next.setWidth(100);
            next.setHeight(32);
            next.setY(320);
            outer.setChildren(new int[]{3, 5});
            scene.getNodes().put(5, next);
            var batch = ByteBuffer.allocate(28).putInt(0x314c5652).putInt(1)
                    .putInt(5).putInt(next.getGeneration()).putInt(16).putLong(0);
            scene.readReveals$main(batch.flip());
            CanvasRevealKt.applyReveals(scene, canvas);
            ValueAnimator.tick(1, .5f);
            expect(outer.getScrollY() == 220f && list.getScrollY() == 120f, "outer replacement moved inner");
            ValueAnimator.tick(0, 1f);
            expect(list.getScrollY() == 240f, "outer replacement cancelled inner");
        } else {
            scene.retireRevealAxes$main(3, false, true);
            expect(ValueAnimator.count() == 1,
                    "inner retirement cancelled outer");
        }
        ValueAnimator.tick(1f);
        expect(outer.getScrollY() == (replace ? 320f : 480f) && list.getScrollY() == (replace ? 240f : 120f),
                "a nested reveal finished at the wrong position");
        expect(ValueAnimator.count() == 0, "retained motion");
    }

    private void revealStopsSwipe(boolean snap, boolean nearest) {
        addRevealTarget();
        if (snap) enableSnap();
        else VelocityTracker.yForTest.put(7, -400f);
        drag();
        owner(ACTION_UP, 260);
        var frame = canvas.frameForTest;
        expect(frame != null, "missing swipe frame");
        if (!nearest) scene.getNodes().get(4).setY(40f);
        reveal(nearest ? 19 : 0);
        expect(canvas.frameForTest == null, "aligned reveal left the swipe scheduled");
        frame.run();
        settled(40f);
    }

    private void revealStopsGlide() {
        addRevealTarget();
        startGlide();
        var frame = canvas.frameForTest;
        reveal(19);
        expect(canvas.frameForTest == null, "aligned element left the row glide scheduled");
        frame.run();
        expect(list.getScrollY() == 0f, "a late glide frame displaced the target");
    }

    private void revealDuringDrag(boolean smooth) {
        addRevealTarget();
        var sent = new ArrayList<ListReport>();
        mountList(sent);
        drag();
        reveal(smooth ? 16 : 0);
        if (ValueAnimator.count() != 0) ValueAnimator.tick(.5f);
        expect(list.getScrollY() == 40f && sent.stream().noneMatch(ListReport::getCompleted),
                "reveal displaced an active drag " + sent);
        owner(ACTION_MOVE, 240);
        owner(ACTION_UP, 240);
        if (ValueAnimator.count() != 0) ValueAnimator.tick(1f);
        var ends = sent.stream().filter(ListReport::getCompleted).map(ListReport::getOffset).toList();
        expect(ends.equals(List.of(60f)) && list.getScrollY() == 60f, "drag lost settlement " + sent);
        expect(sent.stream().allMatch(r -> r.getSequence() == null || r.getEpoch() == 1),
                "a late frame reopened placement " + sent);
    }

    private void revealBeforeDrag() {
        addRevealTarget();
        owner(ACTION_DOWN, 316);
        reveal(16);
        expect(list.getScrollY() == 240f && ValueAnimator.count() == 0, "animation under finger");
        owner(ACTION_MOVE, 260);
        owner(ACTION_UP, 260);
        expect(list.getScrollY() == 280f, "drag after immediate reveal");
    }

    private void dragCatchesReveal() {
        addRevealTarget();
        reveal(16);
        ValueAnimator.tick(.25f);
        owner(ACTION_DOWN, 316);
        owner(ACTION_MOVE, 260);
        expect(list.getScrollY() == 100f && ValueAnimator.count() == 0, "drag missed reveal");
        owner(ACTION_UP, 260);
    }

    private void smoothPlacement(boolean cancel, boolean drag) {
        addRevealTarget();
        var sent = new ArrayList<ListReport>();
        mountList(sent);
        var finger = new Object();
        if (drag) scene.getPlacements$main().begin(scene, 3, finger, true);
        reveal(16);
        ValueAnimator.tick(.25f);
        ValueAnimator.tick(.5f);
        expect(list.getScrollY() == 120f && sent.stream().noneMatch(ListReport::getCompleted),
                "scrollend before the animation ended " + sent);
        if (cancel) scene.cancelReveals$main(canvas);
        else ValueAnimator.tick(1f);
        if (drag) {
            expect(sent.stream().noneMatch(ListReport::getCompleted), "the reveal took over a drag");
            scene.getPlacements$main().rest(scene, 3, finger);
        }
        var ends = sent.stream().filter(ListReport::getCompleted).map(ListReport::getOffset).toList();
        var epochs = sent.stream().filter(r -> Integer.valueOf(0).equals(r.getSequence()))
                .map(ListReport::getEpoch).toList();
        expect(ends.equals(List.of(cancel ? 120f : 240f)) && epochs.equals(List.of(1, 1)) && reports.isEmpty(),
                "unexpected reveal settlement " + sent);
    }

    private void nativeCutoutInNestedScroll() {
        list.setY(12.25f);
        list.setChildren(new int[]{4});
        var inner = new SceneNode(4);
        inner.setParentId(3);
        inner.setKind(KIND_SCROLL);
        inner.setFlags(FLAG_SCROLLS);
        inner.setWidth(300);
        inner.setHeight(200);
        inner.setY(20.25f);
        inner.setChildren(new int[]{5});
        scene.getNodes().put(4, inner);
        var menu = new SceneNode(5);
        menu.setParentId(4);
        menu.setKind(KIND_NATIVE_VIEW);
        menu.setX(10.25f);
        menu.setY(13.25f);
        menu.setWidth(112.5f);
        menu.setHeight(24);
        scene.getNodes().put(5, menu);

        // The projected box spans x=10.25..122.75 and y=45.75..69.75.
        var placed = new NativeBinding(5, new ExactNativeContainer(context), 0);
        placed.setLeftPx(10);
        placed.setTopPx(46);
        placed.setWidthPx(113);
        placed.setHeightPx(24);
        canvas.setNativeViewAncestorCheck$main(id -> id == 1 || id == 3 || id == 4);
        var clips = new BackdropClipOutScratch();
        canvas.setNativeViewPunchClipOut$main((target, id, density, w, h, rect) -> {
            expect(id == 5, "unexpected native cutout");
            if (rect != null) placed.localPunchBounds(rect, w, h);
            var plan = NativeViewBackdropKt.resolveNativeBackdropPlan(
                    scene, id, 0, null, 0, null, ignored -> true, canvas::gestureTransform$main);
            return clips.clipOutAll(target, plan.getCanvasPunchExclusions(), density, w, h);
        });
        checkMenuClear(true);
        // These offsets round to zero for drawing but change the native projection.
        list.setScrollY(0.125f);
        checkMenuClear(false);
        list.setScrollY(0);
        inner.setScrollX(0.125f);
        checkMenuClear(false);
        inner.setScrollX(0);
        list.setOpacity(0.5f);
        checkMenuClear(false);
        list.setOpacity(1);
        inner.setOpacity(0.5f);
        checkMenuClear(false);
        inner.setOpacity(1);
        placed.setScale(1.25f);
        checkMenuClear(false);
        placed.setScale(1);
        placed.setClipRect(new android.graphics.Rect(0, 0, 100, 24));
        checkMenuClear(false);
        placed.setClipRect(null);
        checkMenuClear(true);

        // The backdrop still groups a nearly opaque gesture that the canvas draws in place.
        canvas.gestureTransform$main(1).setOpacity(0.9985f);
        var cover = new SceneNode(6);
        cover.setParentId(4);
        cover.setX(74.25f);
        cover.setY(11.25f);
        cover.setWidth(60);
        cover.setHeight(32);
        cover.setBgColor(0xff202020);
        scene.getNodes().put(6, cover);
        inner.setChildren(new int[]{5, 6});
        var ops = checkMenuClear(true).ops;
        int clear = ops.indexOf(ops.stream().filter(op -> op.isClear).findFirst().orElseThrow());
        var clip = ops.get(clear - 1);
        expect(clip.op.equals("clipOutRect") && clip.l == 64 && clip.r == 124 &&
                ops.get(clear + 1).op.equals("restore"), "expected the right side clipped during CLEAR " + ops);
    }

    private Canvas checkMenuClear(boolean aligned) {
        var target = new Canvas();
        canvas.draw(target);
        var cuts = target.ops.stream().filter(op -> op.isClear).toList();
        expect(cuts.size() == 1, "expected one cutout " + target.ops);
        var cut = cuts.get(0);
        if (aligned) {
            expect(cut.l == -0.25f && cut.t == 0.25f && cut.r == 112.75f && cut.b == 24.25f,
                    "clear must end on the placed edges " + cut);
        } else {
            expect(cut.l == 0 && cut.t == 0 && cut.r == 112.5f && cut.b == 24,
                    "keep the local cutout " + cut);
        }
        return target;
    }

    // This entry point also runs in a host with just the RVL1 presenter.
    public static void main(String[] args) {
        CanvasContactTest.element();
        new CanvasHandoffTest().quietReveals(false);
        new CanvasHandoffTest().quietReveals(true);
        new CanvasHandoffTest().nestedReports();
    }

    static void run() {
        new CanvasHandoffTest().nativeCutoutInNestedScroll();
        new CanvasHandoffTest().revealFieldDuringAnimation(false);
        new CanvasHandoffTest().revealFieldDuringAnimation(true);
        new CanvasHandoffTest().horizontalRevealOutlivesY();
        new CanvasHandoffTest().discreteScrollDoesNotJoinReveal();
        new CanvasHandoffTest().nestedReports();
        new CanvasHandoffTest().nestedReveals(false);
        new CanvasHandoffTest().nestedReveals(true);
        new CanvasHandoffTest().revealStopsSwipe(false, true);
        new CanvasHandoffTest().revealStopsSwipe(true, false);
        new CanvasHandoffTest().revealStopsGlide();
        new CanvasHandoffTest().revealDuringDrag(true);
        new CanvasHandoffTest().revealDuringDrag(false);
        new CanvasHandoffTest().revealBeforeDrag();
        new CanvasHandoffTest().dragCatchesReveal();
        for (var change : BeforeSlop.values()) {
            new CanvasHandoffTest().hiddenBeforeSlop(change, false);
            if (change != BeforeSlop.VISIBLE) new CanvasHandoffTest().hiddenBeforeSlop(change, true);
        }
        for (var end : RippleEnd.values()) {
            var trial = new CanvasHandoffTest();
            trial.registerSheet(false);
            LayoutPanTestKt.testReleasedRipple(trial.canvas, trial.scene, end, android.os.SystemClock::setUptimeMillisForTest);
            trial.expect(trial.presses == (end == RippleEnd.HELD ? 0 : 1), "press count after " + end);
        }
        var pending = new CanvasHandoffTest();
        pending.registerSheet(false);
        LayoutPanTestKt.testScrollFlagBeforeSlop(pending.canvas, pending.scene);
        pending.expect(pending.presses == 1, "lost tap or accidental press on scroll loss");
        pending.expect(pending.commits.equals(List.of(29, 16)), "lost layout pan " + pending.commits);
        new CanvasHandoffTest().topListRetiresBeforeSlop(false);
        new CanvasHandoffTest().topListRetiresBeforeSlop(true);
        new CanvasHandoffTest().sheetKeepsClaimAfterRetirement();
        new CanvasHandoffTest().catchPlacementFling();
        new CanvasHandoffTest().directGestureTakesScroll(true);
        new CanvasHandoffTest().directGestureTakesScroll(false);
        for (boolean lifted : List.of(false, true)) {
            var trial = new CanvasHandoffTest();
            trial.registerSheet(false);
            LayoutPanTestKt.testScrollReportRetirement(trial.canvas, trial.list, trial.reports, lifted);
        }
        new CanvasHandoffTest().directGestureWithReportInFlight();
        new CanvasHandoffTest().swappedIndices();
        new CanvasHandoffTest().secondaryChanges();
        new CanvasHandoffTest().ownerLift();
        new CanvasHandoffTest().ownerMissing();
        new CanvasHandoffTest().missingAtUp();
        new CanvasHandoffTest().undecidedLift();
        new CanvasHandoffTest().edgeRelease();
        new CanvasHandoffTest().listRenewedBeforeFirstMove();
        new CanvasHandoffTest().rejectedNativeRestart();
        new CanvasHandoffTest().retiredListDoesNotRestartSheet();
        new CanvasHandoffTest().listRemovedBeforeSheet();
        new CanvasHandoffTest().snapAfterCancel();
        new CanvasHandoffTest().horizontalSnap();
        new CanvasHandoffTest().sheetOverCoveredPage();
        new CanvasHandoffTest().sheetRemovedBeforeLift();
        new CanvasHandoffTest().sheetReplacedDuringDrag();
        new CanvasHandoffTest().interruptedAfterRemoval();
        new CanvasHandoffTest().sheetRemovedWithScrollWrite();
        new CanvasHandoffTest().sheetRemovedWithOtherAxisWrite();
        new CanvasHandoffTest().sheetRemovedDuringPress();
        new CanvasHandoffTest().unrelatedSyncDuringDrag();
        new CanvasHandoffTest().sheetRemovedDuringSnap();
        new CanvasHandoffTest().sheetRemovedAfterLift();
        new CanvasHandoffTest().flingAfterLift();
        new CanvasHandoffTest().hiddenPlacementFling(true);
        new CanvasHandoffTest().hiddenPlacementFling(false);
        new CanvasHandoffTest().sheetTakeover();
        new CanvasHandoffTest().cancelledOwnerSnap();
        new CanvasHandoffTest().cancelledOwnerFling();
        new CanvasHandoffTest().cancelledSecondary();
        new CanvasHandoffTest().cancelledSheetOwner();
        new CanvasHandoffTest().cancelledDrag();
        for (var change : FlingChange.values()) {
            new CanvasHandoffTest().flingWithReportInFlight(change);
        }
        new CanvasHandoffTest().interruptGlide(false, true, false);
        new CanvasHandoffTest().interruptGlide(false, true, true);
        new CanvasHandoffTest().interruptGlide(true, true, true);
        new CanvasHandoffTest().interruptGlide(false, false, true);
        new CanvasHandoffTest().interruptGlide(true, false, true);
        new CanvasHandoffTest().catchReplacementGlide(false);
        new CanvasHandoffTest().catchReplacementGlide(true);
        for (boolean across : new boolean[]{false, true}) {
            new CanvasHandoffTest().switchGlideAxis(across, false, false, false);
            new CanvasHandoffTest().switchGlideAxis(across, true, false, false);
            new CanvasHandoffTest().switchGlideAxis(across, true, false, true);
            new CanvasHandoffTest().switchGlideAxis(across, false, true, false);
            new CanvasHandoffTest().switchGlideAxis(across, true, true, false);
        }
        new CanvasHandoffTest().promoteAfterRenewal(false);
        new CanvasHandoffTest().promoteAfterRenewal(true);
        new CanvasHandoffTest().clampedGlide(false);
        new CanvasHandoffTest().clampedGlide(true);
        new CanvasHandoffTest().owedBeforeGlide(false, true, false);
        new CanvasHandoffTest().owedBeforeGlide(false, true, true);
        new CanvasHandoffTest().owedBeforeGlide(false, false, true);
        new CanvasHandoffTest().owedBeforeGlide(true, true, false);
        new CanvasHandoffTest().owedBeforeGlide(true, false, false);
        new CanvasHandoffTest().realignedGlide(true);
        new CanvasHandoffTest().realignedGlide(false);
        new CanvasHandoffTest().revealFieldDuringRowGlide(true);
        new CanvasHandoffTest().revealFieldDuringRowGlide(false);
        new CanvasHandoffTest().elementGlide(false);
        new CanvasHandoffTest().elementGlide(true);
        new CanvasHandoffTest().catchGlideBeforeFirstFrame();
        new CanvasHandoffTest().glideWithCorrection(false, false);
        new CanvasHandoffTest().glideWithCorrection(true, false);
        new CanvasHandoffTest().glideWithCorrection(false, true);
        new CanvasHandoffTest().glideWithCorrection(true, true);
        new CanvasHandoffTest().retiredGlide(false);
        new CanvasHandoffTest().retiredGlide(true);
        new CanvasHandoffTest().horizontalGlide(false);
        new CanvasHandoffTest().horizontalGlide(true);
        new CanvasHandoffTest().smoothPlacement(false, false);
        new CanvasHandoffTest().smoothPlacement(true, false);
        new CanvasHandoffTest().smoothPlacement(false, true);
        VelocityTracker.yForTest.clear();
        System.out.println("CanvasHandoffTest passed");
    }
}
