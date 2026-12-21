package exact.android;

import android.view.MotionEvent;
import android.view.VelocityTracker;
import java.nio.ByteBuffer;
import java.util.List;
import static android.view.MotionEvent.*;
import static exact.android.SceneKt.*;

// Reuse the real canvas and recording Android framework from GestureHandoffTest.
final class CanvasContactTest {
    private final ExactCanvasView canvas;
    private final SceneState scene;
    private final SceneNode list;
    private final List<Float> reports;
    private final Runnable halfway;
    private long time;

    CanvasContactTest(ExactCanvasView canvas, SceneState scene, SceneNode list, List<Float> reports, Runnable halfway) {
        this.halfway = halfway;
        this.reports = reports;
        this.canvas = canvas;
        this.scene = scene;
        this.list = list;
    }

    private static void check(boolean ok, String why) {
        if (!ok) throw new AssertionError(why);
    }

    private boolean send(int action, int y) {
        var event = MotionEvent.obtain(1, time += 20, action, 80, y, 0);
        try {
            return canvas.onTouchEvent(event);
        } finally {
            event.recycle();
        }
    }

    private void retire() {
        check(send(ACTION_DOWN, 316), "missing contact");
        list.setInputToken$main(null);
        canvas.onSceneUpdated();
    }

    private int row(SceneNode port) {
        var row = new SceneNode(5);
        row.setParentId(port.getId());
        row.setWidth(100);
        row.setHeight(32);
        row.setY(240);
        port.setChildren(new int[]{5});
        scene.getNodes().put(5, row);
        return row.getId();
    }

    private void glide(int target) {
        var request = ByteBuffer.allocate(24).putInt(target).putInt(1).putInt(0).putInt(0).putInt(1).putInt(0);
        canvas.revealRows$main(request.flip(), true);
    }

    private void queueFadedDrag() {
        queueFadedDrag(false);
    }

    private void queueFadedDrag(boolean writeFirst) {
        list.setQuietHi(30);
        check(send(ACTION_DOWN, 316) && send(ACTION_MOVE, 260) && send(ACTION_MOVE, 240), "missing drag");
        check(list.getScrollY() == 60 && reports.equals(List.of(40f)), "missing deferred offset");
        list.setOpacity(0);
        revealSibling(writeFirst);
    }

    private void revealWhileQuiet(int end, int y, boolean initial) {
        list.setQuietLo(initial ? Float.POSITIVE_INFINITY : 0);
        list.setQuietHi(initial ? Float.NEGATIVE_INFINITY : 30);
        check(send(ACTION_DOWN, 316) && send(ACTION_MOVE, 260) && send(ACTION_MOVE, y), "missing drag");
        float offset = 300 - y;
        check(list.getScrollY() == offset && reports.equals(List.of(40f)), "missing quiet sample");
        revealSibling(false);
        canvas.onScrollReportComplete(3, false, 0, 300);
        check(reports.equals(List.of(40f, 240f)), "sibling woke a quiet drag " + reports);
        canvas.onScrollReportComplete(6, false, 0, 300);
        check(reports.size() == 2, "sibling reply woke a quiet drag");
        check(send(end, y) && reports.equals(List.of(40f, 240f, offset)), "quiet drag lost its settlement");
        canvas.onScrollReportComplete(3, false, 0, 300);
        check(reports.size() == 3, "quiet drag settled twice");
    }

    private void replyDuringFling(boolean earlyStop) {
        list.setQuietHi(30);
        VelocityTracker.yForTest.put(0, -400f);
        check(send(ACTION_DOWN, 316) && send(ACTION_MOVE, 260) && send(ACTION_MOVE, 240), "missing drag");
        revealSibling(false);
        check(send(ACTION_UP, 240) && canvas.frameForTest != null, "no fling after release");
        canvas.onScrollReportComplete(3, false, 0, 300);
        check(reports.equals(List.of(40f, 240f)), "fling woke inside the returned interval " + reports);
        if (!earlyStop) canvas.onScrollReportComplete(6, false, 0, 300);
        check(reports.equals(List.of(40f, 240f)), "sibling reply woke the moving fling " + reports);
        check(send(ACTION_DOWN, 316) && send(ACTION_UP, 316) && canvas.frameForTest == null, "missed fling");
        if (earlyStop) canvas.onScrollReportComplete(6, false, 0, 300);
        canvas.onScrollReportComplete(3, false, 0, 300);
        check(reports.equals(List.of(40f, 240f, 60f)), "wrong fling settlement " + reports);
    }

    private void revealOutsideQuiet(int end) {
        list.setQuietHi(30);
        check(send(ACTION_DOWN, 316) && send(ACTION_MOVE, 260) && send(ACTION_MOVE, 240), "missing drag");
        revealSibling(false);
        canvas.onScrollReportComplete(3, false, 0, 50);
        check(reports.equals(List.of(40f, 60f)), "missed urgent drag " + reports);
        canvas.onScrollReportComplete(3, false, 0, 300);
        check(send(end, 240) && reports.equals(List.of(40f, 60f, 240f)), "missed forced reveal");
        canvas.onScrollReportComplete(6, false, 0, 300);
        check(reports.size() == 3, "duplicate report after urgent drag");
    }

    private void publishWrite(boolean nativeHost) {
        if (nativeHost) canvas.syncGesturesFromScene$main();
        canvas.applyAuthoredScroll$main();
        if (!nativeHost) canvas.syncGesturesFromScene$main();
        canvas.onSceneUpdated();
    }

    private ByteBuffer writeOffset() {
        // A second publication can share the first revision and still carry a new write.
        canvas.applyAuthoredScroll$main();
        var delta = ByteBuffer.allocate(49).order(java.nio.ByteOrder.LITTLE_ENDIAN);
        delta.putLong(scene.getRevision()).putInt(scene.getGeneration()).put((byte) 0);
        delta.putInt(1).putInt(1); // Keep root 1 and leave all seven change counts at zero.
        scene.applyDelta(delta.array());
        var write = SceneMetadataKt.readScrollRequest(scene, list, 8, ByteBuffer.allocate(4).putFloat(120).flip());
        check(SceneMetadataKt.applyScrollBounds(list, null, write, false), "missing write");
        return delta;
    }

    private void revealBesideRestoredWrite(int end, boolean nativeHost) {
        list.setQuietHi(30);
        check(send(ACTION_DOWN, 316) && send(ACTION_MOVE, 260) && reports.equals(List.of(40f)), "missing report");
        var delta = writeOffset();
        list.setQuietHi(300);
        list.setOpacity(0);
        publishWrite(nativeHost);
        check(send(ACTION_MOVE, 240) && list.getScrollY() == 140, "missing hidden move");
        scene.applyDelta(delta.array());
        list.setOpacity(1);
        var sibling = addSibling();
        if (nativeHost) canvas.syncGesturesFromScene$main();
        canvas.applyAuthoredScroll$main();
        if (!nativeHost) canvas.syncGesturesFromScene$main();
        glide(row(sibling));
        canvas.onSceneUpdated();
        check(sibling.getScrollY() == 240 && reports.size() == 1, "missing overlapping reveal");
        canvas.onScrollReportComplete(3, true, 0, 300);
        check(reports.equals(List.of(40f, 140f)), "sibling displaced a restored write " + reports);
        canvas.onScrollReportComplete(3, false, 0, 300);
        check(reports.equals(List.of(40f, 140f, 240f)), "missing sibling report " + reports);
        canvas.onScrollReportComplete(6, false, 0, 300);
        check(send(end, 240) && reports.size() == 3, "repeated the restored write");
    }

    private void writeDuringQuietDrag(int end, boolean nativeHost, boolean hidden, boolean urgent) {
        check(send(ACTION_DOWN, 316) && send(ACTION_MOVE, 260), "missing drag");
        check(list.getScrollY() == 40 && reports.isEmpty(), "expected a quiet drag");
        var delta = writeOffset();
        if (hidden) list.setOpacity(0);
        publishWrite(nativeHost);
        if (hidden) {
            if (urgent) list.setQuietHi(130);
            check(send(ACTION_MOVE, 240) && list.getScrollY() == 140, "missing hidden move");
            check(urgent ? reports.equals(List.of(140f)) : reports.isEmpty(), "wrong hidden delivery " + reports);
            scene.applyDelta(delta.array());
            list.setOpacity(1);
            publishWrite(nativeHost);
        }
        check(reports.equals(List.of(hidden ? 140f : 120f)), "suppressed a write on a held scroller " + reports);
        canvas.onScrollReportComplete(3, false, 0, 300);
        check(reports.size() == 1, "replayed a delivered hidden move " + reports);
        check(send(end, hidden ? 240 : 260) && reports.size() == 1, "repeated a visible write " + reports);
    }

    private SceneNode addSibling() {
        var sibling = new SceneNode(6);
        sibling.setKind(KIND_SCROLL);
        sibling.setFlags(FLAG_SCROLLS);
        sibling.setWidth(400);
        sibling.setHeight(700);
        sibling.setContentHeight(1000);
        sibling.setQuietLo(0);
        sibling.setQuietHi(300);
        scene.getNodes().put(6, sibling);
        scene.setRoots(new int[]{1, 6});
        return sibling;
    }

    private void revealSibling(boolean writeFirst) {
        var sibling = addSibling();
        if (writeFirst) {
            var request = SceneMetadataKt.readScrollRequest(scene, sibling, 8, ByteBuffer.allocate(4).putFloat(120).flip());
            check(SceneMetadataKt.applyScrollBounds(sibling, null, request, false), "missing authored offset");
        }
        canvas.syncGesturesFromScene$main();
        canvas.applyAuthoredScroll$main();
        glide(row(sibling));
        canvas.onSceneUpdated();
        check(sibling.getScrollY() == 240 && reports.equals(List.of(40f)), "missing deferred reveal");
    }

    private void revealAfterWrite() {
        queueFadedDrag(true);
        check(send(ACTION_UP, 240), "missing release after write");
        canvas.onScrollReportComplete(3, false, 0, 300);
        canvas.onScrollReportComplete(3, false, 0, 300);
        check(reports.equals(List.of(40f, 60f, 240f)), "write cancelled a later reveal " + reports);
        canvas.onScrollReportComplete(6, false, 0, 300);
        canvas.applyAuthoredScroll$main();
        canvas.onSceneUpdated();
        check(reports.size() == 3, "repeated a superseded write");
    }

    private void replaceFadedDrag(int end) {
        queueFadedDrag();
        check(send(end, 240), "missing lift before write");
        scene.setRevision(scene.getRevision() + 1);
        var write = SceneMetadataKt.readScrollRequest(scene, list, 8, ByteBuffer.allocate(4).putFloat(120).flip());
        check(SceneMetadataKt.applyScrollBounds(list, null, write, false), "missing replacement write");
        canvas.syncGesturesFromScene$main();
        canvas.applyAuthoredScroll$main();
        canvas.onSceneUpdated();
        canvas.onScrollReportComplete(3, true, 0, 0);
        check(reports.equals(List.of(40f, 240f)), "hidden write bypassed visibility " + reports);
        canvas.onScrollReportComplete(6, false, 0, 300);
        list.setOpacity(1);
        scene.setRevision(scene.getRevision() + 1);
        canvas.applyAuthoredScroll$main();
        canvas.syncGesturesFromScene$main();
        canvas.onSceneUpdated();
        check(reports.equals(List.of(40f, 240f, 120f)), "restored write failed " + reports);
        canvas.onScrollReportComplete(3, false, 0, 200);
        check(reports.size() == 3 && list.getQuietHi() == 200, "replacement reported twice or lost its reply");
    }

    private void revealBesideFadedDrag(boolean earlyReply, int end) {
        queueFadedDrag();
        if (earlyReply) {
            canvas.onScrollReportComplete(3, false, 0, 300);
            check(reports.equals(List.of(40f, 240f)), "early reply woke a faded drag " + reports);
        }
        check(send(end, 240), "missing release");
        canvas.onSceneUpdated();
        if (earlyReply) {
            canvas.onScrollReportComplete(6, false, 0, 300);
            check(reports.equals(List.of(40f, 240f, 60f)), "lost faded drag after reveal " + reports);
            canvas.onScrollReportComplete(3, false, 0, 300);
        } else {
            canvas.onScrollReportComplete(3, false, 0, 300);
            check(reports.equals(List.of(40f, 60f)), "sibling displaced settled drag " + reports);
            canvas.onScrollReportComplete(3, false, 0, 300);
            check(reports.equals(List.of(40f, 60f, 240f)), "missing sibling report " + reports);
            canvas.onScrollReportComplete(6, false, 0, 300);
        }
        check(reports.size() == 3, "replayed a settled offset");
    }

    private void retiredGlide(boolean other, int end) {
        retire();
        var port = list;
        if (other) {
            port = new SceneNode(6);
            port.setKind(KIND_SCROLL);
            port.setFlags(FLAG_SCROLLS);
            port.setWidth(400);
            port.setHeight(700);
            port.setContentHeight(1000);
            scene.getNodes().put(6, port);
            scene.setRoots(new int[]{1, 6});
            canvas.onSceneUpdated();
        }
        int target = row(port);
        glide(target);
        float at = port.getScrollY();
        check(send(ACTION_MOVE, 260), "lost physical stream");
        check(port.getScrollY() == at, "retired MOVE dragged reveal owner " + port.getId());
        check(at == 240 && canvas.frameForTest == null, "glide started under retired finger");
        check(send(end, 260), "lost terminal sample");
        scene.getNodes().get(target).setY(180);
        glide(target);
        var frame = canvas.frameForTest;
        check(frame != null && port.getScrollY() == 240, "release did not re-enable animation");
        canvas.frameForTest = null;
        frame.run();
        check(port.getScrollY() == 180 && canvas.frameForTest == null, "post-release glide never landed");
    }

    private void nativeCancel() {
        scene.setTrackNativeViews(true);
        var child = new SceneNode(4);
        child.setParentId(3);
        child.setKind(KIND_NATIVE_VIEW);
        child.setWidth(400);
        child.setHeight(700);
        scene.getNodes().put(4, child);
        int target = row(list);
        list.setChildren(new int[]{4, 5});
        var down = MotionEvent.obtain(1, time += 20, ACTION_DOWN, 80, 316, 0);
        var cancel = MotionEvent.obtain(1, time += 20, ACTION_CANCEL, 80, 316, 0);
        try {
            check(canvas.dispatchNativeViewHandoffTouch$main(4, down), "native contact rejected");
            list.setInputToken$main(null);
            canvas.onSceneUpdated();
            check(!send(ACTION_UP, 316), "canvas UP released the native contact");
            glide(target);
            check(list.getScrollY() == 240 && canvas.frameForTest == null, "native contact lost before cancel");
            check(canvas.dispatchNativeViewHandoffTouch$main(4, cancel), "native cancel rejected");
            scene.getNodes().get(target).setY(180);
            glide(target);
            check(canvas.frameForTest != null, "native cancel left animation blocked");
            canvas.detachForTest();
        } finally {
            down.recycle();
            cancel.recycle();
        }
    }

    private void fieldDetach() {
        // The editor replays its saved hit, even if the canvas has moved since DOWN.
        var hit = new CanvasHitResult();
        hit.include(list);
        var down = MotionEvent.obtain(1, time += 20, ACTION_DOWN, 450, 316, 0);
        try {
            check(canvas.handleTouch$main(down, hit, 0), "field DOWN rejected");
        } finally {
            down.recycle();
        }
        var move = MotionEvent.obtain(1, time += 20, ACTION_MOVE, 450, 260, 0);
        try {
            check(canvas.onTouchEvent(move) && list.getScrollY() == 40, "field handoff lost saved hit");
        } finally {
            move.recycle();
        }
        canvas.detachForTest();
        check(!send(ACTION_MOVE, 220) && !send(ACTION_UP, 220), "detached field stream still routed");
        check(list.getScrollY() == 40, "detached contact moved list");
        check(send(ACTION_DOWN, 316) && send(ACTION_MOVE, 260) && send(ACTION_UP, 260)
                && list.getScrollY() == 80, "new contact after detach");
    }

    private enum DragChange { FADE, NO_HEIGHT, NO_WIDTH, OTHER_DIALOG, DETACHED }

    private void changedDuringDrag(DragChange change) {
        VelocityTracker.yForTest.put(0, -400f);
        check(send(ACTION_DOWN, 316) && send(ACTION_MOVE, 260) && list.getScrollY() == 40, "missing drag");
        var parent = scene.getNodes().get(1);
        switch (change) {
            case FADE -> parent.setOpacity(0);
            case NO_HEIGHT -> list.setHeight(0);
            case NO_WIDTH -> list.setWidth(0);
            case OTHER_DIALOG -> parent.setFlags(FLAG_DIALOG_ROOT);
            case DETACHED -> scene.setRoots(new int[0]);
        }
        canvas.onSceneUpdated();
        check(send(ACTION_MOVE, 240) && list.getScrollY() == (change == DragChange.FADE ? 60f : 40f),
                "wrong capture after " + change);
        check(send(ACTION_UP, 240) && canvas.frameForTest == null, "invisible list coasted after " + change);
        if (change == DragChange.FADE) {
            check(reports.equals(List.of(60f)), "lost final offset through fade " + reports);
        } else check(reports.isEmpty(), "retired list reported after " + change);
    }

    private void fadeDuringDrag(boolean pending, int end) {
        if (pending) list.setQuietHi(30);
        check(send(ACTION_DOWN, 316) && send(ACTION_MOVE, 260), "missing drag");
        list.setOpacity(0);
        canvas.syncGesturesFromScene$main();
        canvas.applyAuthoredScroll$main();
        canvas.onSceneUpdated();
        if (pending) check(send(ACTION_MOVE, 240), "missing second move");
        check(send(end, 240) && canvas.frameForTest == null && reports.equals(List.of(40f)),
                "lost last visible move " + reports);
        canvas.onSceneUpdated();
        canvas.onScrollReportComplete(3, false, 0, 300);
        check(reports.equals(pending ? List.of(40f, 60f) : List.of(40f)), "lost queued offset on fade " + reports);
        if (pending) canvas.onScrollReportComplete(3, false, 0, 300);
        list.setOpacity(1);
        canvas.onSceneUpdated();
        check(reports.size() == (pending ? 2 : 1), "replayed the same offset after fade");
    }

    private void replacementWrite(boolean pending, boolean glide) {
        if (pending) list.setQuietHi(30);
        if (glide) {
            glide(row(list));
            check(canvas.frameForTest != null && reports.isEmpty(), "missing glide");
        } else {
            check(send(ACTION_DOWN, 316) && send(ACTION_MOVE, 260) && list.getScrollY() == 40, "missing drag");
            check(reports.equals(pending ? List.of(40f) : List.of()), "wrong first offset");
        }
        scene.setRevision(scene.getRevision() + 1);
        list.setInputToken$main(null);
        var write = SceneMetadataKt.readScrollRequest(scene, list, 8, ByteBuffer.allocate(4).putFloat(120).flip());
        check(SceneMetadataKt.applyScrollBounds(list, null, write, false), "missing replacement write");
        canvas.syncGesturesFromScene$main();
        canvas.applyAuthoredScroll$main();
        canvas.onSceneUpdated();
        if (pending) {
            canvas.onScrollReportComplete(3, false, 0, 300);
            check(list.getQuietHi() == 30, "old reply silenced replacement write");
        }
        if (!glide) check(send(ACTION_UP, 260), "lost release");
        check(reports.equals(pending ? List.of(40f, 120f) : List.of(120f)),
                "retired motion erased replacement write " + reports);
        canvas.onScrollReportComplete(3, false, 0, 200);
        check(list.getQuietHi() == 200 && canvas.frameForTest == null, "replacement still in motion or missing reply");
    }

    private void nextDragBeforeReply(int end, boolean reporting) {
        list.setQuietHi(30);
        check(send(ACTION_DOWN, 316) && send(ACTION_MOVE, 260), "missing drag");
        list.setOpacity(0);
        canvas.onSceneUpdated();
        check(send(ACTION_MOVE, 280) && send(end, 280) && list.getScrollY() == 20, "missing final move");
        check(reports.equals(List.of(40f)), "expected outstanding report");

        var next = new SceneNode(6);
        next.setKind(KIND_SCROLL);
        next.setFlags(FLAG_SCROLLS);
        next.setWidth(400);
        next.setHeight(700);
        next.setContentHeight(1000);
        next.setQuietLo(reporting ? 0 : Float.NEGATIVE_INFINITY);
        next.setQuietHi(reporting ? 300 : Float.POSITIVE_INFINITY);
        scene.getNodes().put(6, next);
        scene.setRoots(new int[]{1, 6});
        canvas.onSceneUpdated();
        check(send(ACTION_DOWN, 316) && send(ACTION_MOVE, 260) && next.getScrollY() == 40, "no second drag");
        canvas.onScrollReportComplete(3, false, 0, 300);
        canvas.onSceneUpdated();
        check(send(ACTION_UP, 260), "lost second release");
        check(reports.equals(List.of(40f, 20f)), (reporting
                ? "second reporting drag displaced prior settlement " : "later drag silenced previous settlement ") + reports);
        canvas.onScrollReportComplete(3, false, 0, 300);
        if (reporting) {
            check(reports.equals(List.of(40f, 20f, 40f)), "second settlement lost " + reports);
            canvas.onScrollReportComplete(6, false, 0, 300);
        }
        check(reports.size() == (reporting ? 3 : 2), "repeated the previous settlement");
    }

    private void sidewaysBeforeReply(boolean reveal, int end) {
        if (reveal) {
            queueFadedDrag();
            check(send(end, 240), "missing release before reveal reply");
            canvas.onScrollReportComplete(3, false, 0, 300);
            check(reports.equals(List.of(40f, 60f)), "missing first settlement");
        } else {
            list.setQuietHi(30);
            check(send(ACTION_DOWN, 316) && send(ACTION_MOVE, 260) && send(ACTION_MOVE, 280), "missing drag");
            check(send(end, 280) && list.getScrollY() == 20 && reports.equals(List.of(40f)), "missing lift");
        }
        // Swipe the non-scrolling footer below both lists.
        list.setHeight(300);
        if (reveal) scene.getNodes().get(6).setHeight(300);
        canvas.onSceneUpdated();
        check(send(ACTION_DOWN, 316), "no second contact");
        var move = MotionEvent.obtain(1, time += 20, ACTION_MOVE, 180, 316, 0);
        try {
            check(canvas.onTouchEvent(move), "no sideways drag");
        } finally {
            move.recycle();
        }
        canvas.onScrollReportComplete(3, false, 0, 300);
        check(send(ACTION_UP, 316), "no second lift");
        var expected = reveal ? List.of(40f, 60f, 240f) : List.of(40f, 20f);
        check(reports.equals(expected), "sideways drag hid settled offset " + expected + " got " + reports);
        canvas.onScrollReportComplete(reveal ? 6 : 3, false, 0, 300);
        check(reports.equals(expected), "settled twice");
    }

    private void dragAfterReveal(boolean fade, int end) {
        queueFadedDrag();
        check(send(end, 240), "missing first lift");
        var next = scene.getNodes().get(6);
        check(send(ACTION_DOWN, 316) && send(ACTION_MOVE, 260) && next.getScrollY() == 280, "no new drag");
        if (fade) {
            next.setOpacity(0);
            canvas.onSceneUpdated();
            check(send(end, 260), "missing faded release");
            next.setOpacity(1);
            canvas.onSceneUpdated();
            check(send(ACTION_DOWN, 316) && send(ACTION_MOVE, 372) && next.getScrollY() == 240, "no return drag");
            check(send(end, 372), "missing visible release");
            next.setOpacity(0);
            canvas.onSceneUpdated();
        }
        canvas.onScrollReportComplete(3, false, 0, 300);
        canvas.onScrollReportComplete(3, false, 0, 300);
        check(reports.equals(List.of(40f, 60f)), "fresh drag inherited settlement, fade " + fade + ": " + reports);
        if (!fade) {
            check(send(end, 260) && reports.equals(List.of(40f, 60f, 280f)), "missing new settlement");
            canvas.onScrollReportComplete(6, false, 0, 300);
            check(reports.size() == 3, "duplicate settlement");
        }
    }

    private void replaceOuterBeforeSlop() {
        var outer = scene.getNodes().get(1);
        outer.setFlags(FLAG_SCROLLS);
        outer.setContentHeight(1200);
        check(send(ACTION_DOWN, 316), "missing nested press");
        scene.setRevision(scene.getRevision() + 1);
        outer.setInputToken$main(null);
        var write = SceneMetadataKt.readScrollRequest(scene, list, 8, ByteBuffer.allocate(4).putFloat(120).flip());
        check(SceneMetadataKt.applyScrollBounds(list, null, write, false), "missing inner write");
        canvas.syncGesturesFromScene$main();
        canvas.applyAuthoredScroll$main();
        canvas.onSceneUpdated();
        check(reports.equals(List.of(120f)), "outer renewal erased live inner write " + reports);
        check(send(ACTION_MOVE, 260) && send(ACTION_UP, 260) && list.getScrollY() == 120, "stale drag");
        canvas.onScrollReportComplete(3, false, 0, 200);
        check(reports.size() == 1 && list.getQuietHi() == 200, "lost new reply");
    }

    private void catchQuietFling(boolean outstanding) {
        if (outstanding) list.setQuietHi(30);
        VelocityTracker.yForTest.put(0, -400f);
        check(send(ACTION_DOWN, 316) && send(ACTION_MOVE, 260) && send(ACTION_UP, 260), "missing fling");
        halfway.run();
        float held = list.getScrollY();
        check(held > 40 && canvas.frameForTest != null, "fling did not advance");
        list.setHeight(300);
        canvas.onSceneUpdated();
        check(send(ACTION_DOWN, 316) && canvas.frameForTest == null, "missed the moving list");
        if (outstanding) {
            check(reports.equals(List.of(40f)) && send(ACTION_MOVE, 372), "no intervening drag");
            canvas.onScrollReportComplete(3, false, 0, 300);
        }
        check(send(ACTION_UP, 316) && list.getScrollY() == held, "tap moved the list");
        var expected = outstanding ? List.of(40f, held) : List.of(held);
        check(reports.equals(expected), "tap lost the stopped fling, outstanding " + outstanding + ": " + reports);
        canvas.onScrollReportComplete(3, false, 0, 300);
        check(reports.equals(expected), "reported a stopped fling twice");
    }

    private void flingDetach() {
        VelocityTracker.yForTest.put(0, -400f);
        check(send(ACTION_DOWN, 316) && send(ACTION_MOVE, 260) && send(ACTION_UP, 260), "missing drag");
        var frame = canvas.frameForTest;
        check(frame != null && list.getScrollY() == 40, "expected fling");
        canvas.detachForTest();
        check(canvas.frameForTest == null, "detached canvas kept the fling callback");
        frame.run();
        check(list.getScrollY() == 40, "late frame moved a detached list");
    }

    private void revealElement(int target) {
        var request = ByteBuffer.allocate(28).putInt(0x314c5652).putInt(1)
                .putInt(target).putInt(scene.getNodes().get(target).getGeneration()).putInt(16).putLong(0);
        scene.readReveals$main(request.flip());
        CanvasRevealKt.applyReveals(scene, canvas);
    }

    private int halfwayThroughReveal() {
        int target = row(list);
        revealElement(target);
        android.animation.ValueAnimator.tick(.5f);
        check(list.getScrollY() == 120 && reports.isEmpty(), "no quiet element reveal");
        return target;
    }

    private enum RevealEnd { TAP, CANCEL, HIDDEN_TARGET, ALIGNED, CLAMPED, REPLACED, WRITTEN, RENEWED }

    private void finishElementReveal(RevealEnd change) {
        int id = halfwayThroughReveal();
        var target = scene.getNodes().get(id);
        float expected = 120;
        switch (change) {
            case TAP -> check(send(ACTION_DOWN, 316) && send(ACTION_UP, 316), "missed reveal tap");
            case CANCEL -> canvas.cancelInteraction$main();
            case HIDDEN_TARGET -> {
                target.setOpacity(0);
                android.animation.ValueAnimator.tick(.75f);
            }
            case ALIGNED -> {
                target.setY(120);
                revealElement(id);
            }
            case CLAMPED -> {
                list.setContentHeight(820);
                android.animation.ValueAnimator.tick(1f);
            }
            case REPLACED -> {
                expected = 180;
                target.setY(expected);
                revealElement(id);
                check(reports.isEmpty(), "moving replacement reported the old destination");
                android.animation.ValueAnimator.tick(1f);
            }
            case WRITTEN -> {
                expected = 90;
                var write = SceneMetadataKt.readScrollRequest(scene, list, 8, ByteBuffer.allocate(4).putFloat(expected).flip());
                check(SceneMetadataKt.applyScrollBounds(list, null, write, false), "missing superseding write");
                canvas.applyAuthoredScroll$main();
                canvas.onSceneUpdated();
            }
            case RENEWED -> {
                scene.retireReveals$main(java.util.Set.of(3));
                list.setInputToken$main(null);
                canvas.onSceneUpdated();
                check(reports.isEmpty() && android.animation.ValueAnimator.count() == 0, "renewed owner reported");
                return;
            }
        }
        check(android.animation.ValueAnimator.count() == 0 && list.getScrollY() == expected
                && reports.equals(List.of(expected)), "reveal settlement " + change + " " + reports);
        canvas.onScrollReportComplete(3, false, 0, 300);
        check(reports.size() == 1, "duplicate reveal settlement " + change);
    }

    private void stopElementReveal(boolean collapsed) {
        halfwayThroughReveal();
        if (collapsed) list.setHeight(0);
        else list.setInert(true);
        android.animation.ValueAnimator.tick(.75f);
        check(list.getScrollY() == 120 && reports.isEmpty() && android.animation.ValueAnimator.count() == 0,
                "element moved a stationary wrapper during animation");
    }

    static void element() {
        for (var change : RevealEnd.values()) CanvasHandoffTest.contact().finishElementReveal(change);
        CanvasHandoffTest.contact().stopElementReveal(false);
        CanvasHandoffTest.contact().stopElementReveal(true);
        var f = CanvasHandoffTest.contact();
        f.retire();
        int target = f.row(f.list);
        var request = ByteBuffer.allocate(28).putInt(0x314c5652).putInt(1)
                .putInt(target).putInt(f.scene.getNodes().get(target).getGeneration()).putInt(16).putLong(0);
        f.scene.readReveals$main(request.flip());
        CanvasRevealKt.applyReveals(f.scene, f.canvas);
        check(f.list.getScrollY() == 240 && android.animation.ValueAnimator.count() == 0,
                "element reveal animated under retired finger");
        check(f.send(ACTION_UP, 316) && f.canvas.getCanAnimateReveal$main(), "release left element reveal blocked");
    }

    public static void main(String[] args) {
        var f = CanvasHandoffTest.contact();
        f.retire();
        check(!f.canvas.getCanAnimateReveal$main(), "retirement lost the physical contact");
        check(f.send(ACTION_CANCEL, 316) && f.canvas.getCanAnimateReveal$main(), "cancel retained the contact");
        plain();
    }

    static void plain() {
        for (var change : DragChange.values()) CanvasHandoffTest.contact().changedDuringDrag(change);
        for (int action : new int[]{ACTION_UP, ACTION_CANCEL}) {
            CanvasHandoffTest.contact().fadeDuringDrag(false, action);
            CanvasHandoffTest.contact().fadeDuringDrag(true, action);
        }
        CanvasHandoffTest.contact().replacementWrite(false, false);
        CanvasHandoffTest.contact().replacementWrite(true, false);
        for (int end : new int[]{ACTION_UP, ACTION_CANCEL}) {
            CanvasHandoffTest.contact().sidewaysBeforeReply(false, end);
            CanvasHandoffTest.contact().nextDragBeforeReply(end, false);
            CanvasHandoffTest.contact().nextDragBeforeReply(end, true);
        }
        CanvasHandoffTest.contact().replaceOuterBeforeSlop();
        CanvasHandoffTest.contact().catchQuietFling(false);
        CanvasHandoffTest.contact().catchQuietFling(true);
        CanvasHandoffTest.contact().flingDetach();
        CanvasHandoffTest.contact().fieldDetach();
    }

    private void revealBesideFling() {
        VelocityTracker.yForTest.put(0, -400f);
        check(send(ACTION_DOWN, 316) && send(ACTION_MOVE, 260) && send(ACTION_UP, 260), "missing fling");
        halfway.run();
        float held = list.getScrollY();
        check(held > 40 && canvas.frameForTest != null, "fling did not advance");
        var sibling = addSibling();
        revealElement(row(sibling));
        android.animation.ValueAnimator.tick(.5f);
        canvas.onSceneUpdated();
        check(canvas.frameForTest != null && sibling.getScrollY() == 120 && reports.isEmpty(),
                "moving reveal woke a quiet owner during fling " + reports);
        android.animation.ValueAnimator.tick(1f);
        canvas.onScrollReportComplete(6, false, 0, 300);
        check(reports.equals(List.of(240f)), "reveal reply woke the fling " + reports);
        check(send(ACTION_DOWN, 316) && send(ACTION_UP, 316), "missed the fling");
        canvas.onScrollReportComplete(3, false, 0, 300);
        check(reports.equals(List.of(240f, held)), "reveal lost the fling settlement " + reports);
    }

    static void full() {
        CanvasHandoffTest.contact().revealBesideFling();
        CanvasHandoffTest.contact().revealAfterWrite();
        CanvasHandoffTest.contact().replyDuringFling(false);
        CanvasHandoffTest.contact().replyDuringFling(true);
        for (int end : new int[]{ACTION_UP, ACTION_CANCEL}) {
            CanvasHandoffTest.contact().dragAfterReveal(true, end);
            CanvasHandoffTest.contact().dragAfterReveal(false, end);
            CanvasHandoffTest.contact().sidewaysBeforeReply(true, end);
            CanvasHandoffTest.contact().replaceFadedDrag(end);
            CanvasHandoffTest.contact().revealBesideFadedDrag(false, end);
            CanvasHandoffTest.contact().revealWhileQuiet(end, 280, false);
            CanvasHandoffTest.contact().revealWhileQuiet(end, 240, false);
            CanvasHandoffTest.contact().revealWhileQuiet(end, 240, true);
            CanvasHandoffTest.contact().revealOutsideQuiet(end);
            for (boolean nativeHost : new boolean[]{false, true}) {
                CanvasHandoffTest.contact().writeDuringQuietDrag(end, nativeHost, false, false);
                CanvasHandoffTest.contact().writeDuringQuietDrag(end, nativeHost, true, false);
                CanvasHandoffTest.contact().writeDuringQuietDrag(end, nativeHost, true, true);
                CanvasHandoffTest.contact().revealBesideRestoredWrite(end, nativeHost);
            }
            CanvasHandoffTest.contact().revealBesideFadedDrag(true, end);
        }
        CanvasHandoffTest.contact().retiredGlide(false, ACTION_UP);
        CanvasHandoffTest.contact().retiredGlide(true, ACTION_CANCEL);
        CanvasHandoffTest.contact().replacementWrite(false, true);
        CanvasHandoffTest.contact().nativeCancel();
        element();
        plain();
    }
}
