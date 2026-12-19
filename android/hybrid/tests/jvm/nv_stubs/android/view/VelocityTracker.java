package android.view;

import java.util.ArrayList;
import java.util.List;

// Record the samples presented to Android. The device owns the velocity estimator.
public final class VelocityTracker {
    public record Sample(int action, long time, float x, float y, int pointerId) {}
    public final List<Sample> samples = new ArrayList<>();

    public static VelocityTracker obtain() { return new VelocityTracker(); }

    public void addMovement(MotionEvent event) {
        if (event.getActionMasked() == MotionEvent.ACTION_DOWN) samples.clear();
        samples.add(new Sample(event.getActionMasked(), event.getEventTime(), event.getX(), event.getY(), event.getPointerId(0)));
    }

    public void recycle() { samples.clear(); }
}
