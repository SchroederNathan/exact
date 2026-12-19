package exact.android;

import android.animation.ValueAnimator;
import android.content.Context;
import android.os.Build;
import android.os.SystemClock;
import android.view.Choreographer;
import android.view.MotionEvent;
import android.view.View;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.List;
import kotlin.Unit;
import static exact.android.Native.*;

// Feed the MOTN and gesture style sections to the real canvas decoder and controller.
// The Rust gesture tests cover spring samples. These checks pin which node owns the clock.
final class PhotoTimingTest {
    private static final int ID = 8;
    private static final long SCALE = (1L << 32) + ID;
    private final SceneState scene = new SceneState();
    private final GestureController controller;
    private int elapsed;

    private PhotoTimingTest(String gesture) {
        motion.clear();
        activeSample = false;
        Build.VERSION.SDK_INT = 34;
        ValueAnimator.enabled = true;
        SystemClock.setUptimeMillisForTest(1000);
        var view = new View(new Context());
        view.setSizeForTest(400, 700);
        var node = new SceneNode(ID);
        node.setGestureSpec(gesture);
        scene.getNodes().put(ID, node);
        if (!gesture.isEmpty()) scene.getGestureNodeIds().add(ID);
        controller = new GestureController(view, scene, 1f, 16f,
                (id, kind, data) -> Unit.INSTANCE, (target, scroll) -> Unit.INSTANCE, () -> Unit.INSTANCE);
    }

    private double now() { return elapsed / 1000.0; }

    private void step() {
        elapsed += 20;
        SystemClock.setUptimeMillisForTest(1000 + elapsed);
    }

    private void expect(Object... expected) {
        if (!motion.equals(List.of(expected))) {
            throw new AssertionError("at " + now() + " expected " + List.of(expected) + ", got " + motion);
        }
        motion.clear();
    }

    private void timing(int curve, float scale) {
        var record = ByteBuffer.allocate(64).order(ByteOrder.LITTLE_ENDIAN);
        record.putInt(0x4e544f4d).putInt(1).putInt(ID).putInt(0).putInt(0).putInt(0);
        record.putFloat(0).putFloat(0).putFloat(scale).putInt(1);
        record.putInt(curve).putFloat(curve == 1 ? .25f : 0).putFloat(0);
        record.putFloat(curve == 5 ? 654 : 0).putFloat(curve == 5 ? 41 : 0).putFloat(curve == 5 ? 1 : 0);
        CanvasMotionKt.readMotion(scene, record.flip());
        if (record.hasRemaining()) throw new AssertionError("unread MOTN");
    }

    private void pose(int mask, float x, float y, float scale) {
        var record = ByteBuffer.allocate(33).order(ByteOrder.LITTLE_ENDIAN);
        record.putInt(1).putInt(ID).put((byte) mask).putFloat(x).putFloat(y).putFloat(scale);
        record.putFloat(0).putFloat(1).putFloat(0);
        CanvasMotionKt.readGestureStyles(scene, record.flip());
        if (record.hasRemaining()) throw new AssertionError("unread gesture style");
    }

    private Clock photoClock(int curve) {
        return new Clock(ID, true, 1, curve, 0, 0, curve == 5 ? 654 : 0,
                curve == 5 ? 41 : 0, curve == 5 ? 1 : 0, 0, now());
    }

    private void mount() {
        timing(5, 1);
        pose(3, 12, 4, 2);
        controller.syncFromScene();
        expect(photoClock(-1), new Style(ID, 0, 12, 4, now()), new Style(ID, 1, 2, 0, now()),
                photoClock(5), new Sample(ID, now()));
    }

    private void move() {
        mount();
        step();
        activeSample = true;
        pose(3, 80, -20, 3);
        controller.syncFromScene();
        expectMoved(5);
    }

    private void expectMoved(int curve) {
        expect(photoClock(curve), new Style(ID, 0, 80, -20, now()),
                new Style(ID, 1, 3, 0, now()), new Sample(ID, now()));
    }

    private void frame() throws ReflectiveOperationException {
        if (!controller.isAnimating()) throw new AssertionError("no running clock");
        step();
        var callback = (Choreographer.FrameCallback) GestureHandoffTest.field("frameCallback").get(controller);
        callback.doFrame(SystemClock.uptimeMillis() * 1_000_000L);
    }

    private void conditionalNone() {
        move();
        step();
        // Only the timing changes. A "none" row has an explicit zero curve and duration.
        timing(0, 1);
        activeSample = false;
        controller.syncFromScene();
        expectMoved(0);
        step();
        timing(5, 1);
        controller.syncFromScene();
        expectMoved(5);
        step();
        pose(3, 0, 0, 1);
        controller.syncFromScene();
        expect(photoClock(5), new Style(ID, 0, 0, 0, now()), new Style(ID, 1, 1, 0, now()),
                new Sample(ID, now()));
    }

    private void disabledDuringFrame() throws ReflectiveOperationException {
        move();
        frame();
        expect(new Advance(now()), new Sample(ID, now()));
        ValueAnimator.enabled = false;
        frame();
        expect(photoClock(-1), new Advance(now()), new Sample(ID, now()));
        // A held transform can keep frames alive. Do not reset its clock twice.
        frame();
        expect(new Advance(now()), new Sample(ID, now()));
        ValueAnimator.enabled = true;
        activeSample = false;
        frame();
        expect(photoClock(5), new Advance(now()), new Sample(ID, now()));
        if (controller.isAnimating()) throw new AssertionError("clock did not stop");
    }

    private void mountDisabled() {
        ValueAnimator.enabled = false;
        timing(5, 1);
        pose(3, 12, 4, 2);
        controller.syncFromScene();
        expect(photoClock(-1), new Style(ID, 0, 12, 4, now()), new Style(ID, 1, 2, 0, now()),
                new Sample(ID, now()));
    }

    private void disabledAtMount() {
        mountDisabled();
        step();
        ValueAnimator.enabled = true;
        pose(3, 80, -20, 3);
        controller.syncFromScene();
        expectMoved(5);
    }

    private void touch(int action) {
        step();
        var event = MotionEvent.obtain(1000, SystemClock.uptimeMillis(), action, 12, 44, 0);
        controller.onTouchEvent(event, new int[]{ID}, 0);
        event.recycle();
    }

    private void restoredBeforeTouch() {
        mountDisabled();
        ValueAnimator.enabled = true;
        touch(MotionEvent.ACTION_DOWN);
        expect(photoClock(5), new Pointer(0, now()));
    }

    private void disabledBeforeRelease() {
        mount();
        touch(MotionEvent.ACTION_DOWN);
        expect(new Pointer(0, now()));
        ValueAnimator.enabled = false;
        touch(MotionEvent.ACTION_UP);
        expect(photoClock(-1), new Pointer(2, now()), new Sample(ID, now()));
    }

    private void plainPan() throws ReflectiveOperationException {
        pose(1, 12, 4, 1);
        activeSample = true;
        controller.syncFromScene();
        expect(new Style(ID, 0, 12, 4, now()), new Sample(ID, now()));
        ValueAnimator.enabled = false;
        activeSample = false;
        frame();
        expect(new Advance(now()), new Sample(ID, now()));
    }

    private void ordinaryScale() throws ReflectiveOperationException {
        timing(1, 2);
        activeSample = true;
        controller.syncFromScene();
        expect(new Clock(SCALE, false, 2, 1, .25, 0, 0, 0, 0, 0, now()), new Sample(SCALE, now()));
        ValueAnimator.enabled = false;
        activeSample = false;
        frame();
        expect(new Detach(SCALE), new Clock(SCALE, false, 2, -1, 0, 0, 0, 0, 0, 0, now()),
                new Advance(now()), new Sample(SCALE, now()));
    }

    static void run() throws ReflectiveOperationException {
        int sdk = Build.VERSION.SDK_INT;
        long start = SystemClock.uptimeMillis();
        try {
            new PhotoTimingTest("photo-transform()").conditionalNone();
            new PhotoTimingTest("photo-transform()").disabledAtMount();
            new PhotoTimingTest("photo-transform()").disabledDuringFrame();
            new PhotoTimingTest("photo-transform()").restoredBeforeTouch();
            new PhotoTimingTest("photo-transform()").disabledBeforeRelease();
            new PhotoTimingTest("pan()").plainPan();
            new PhotoTimingTest("").ordinaryScale();
        } finally {
            motion.clear();
            activeSample = false;
            ValueAnimator.enabled = true;
            Build.VERSION.SDK_INT = sdk;
            SystemClock.setUptimeMillisForTest(start);
        }
        System.out.println("PhotoTimingTest passed");
    }
}
