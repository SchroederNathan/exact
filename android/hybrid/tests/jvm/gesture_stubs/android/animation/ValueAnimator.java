package android.animation;

import java.util.ArrayList;

// Owners in a nested scroll chain each have their own animation clock.
public final class ValueAnimator extends Animator {
    public interface AnimatorUpdateListener {
        void onAnimationUpdate(ValueAnimator animation);
    }

    public static boolean enabled = true;
    private static final ArrayList<ValueAnimator> active = new ArrayList<>();
    private float fraction;
    private AnimatorUpdateListener update;

    public static ValueAnimator ofFloat(float... stops) { return new ValueAnimator(); }
    public static boolean areAnimatorsEnabled() { return enabled; }
    public void addUpdateListener(AnimatorUpdateListener listener) { update = listener; }
    public float getAnimatedFraction() { return fraction; }

    public void start() {
        if (active.contains(this)) throw new AssertionError("Animation already running");
        active.add(this);
        tick(active.size() - 1, 0f);
    }

    @Override public void cancel() {
        active.remove(this);
        super.cancel();
    }

    public static int count() { return active.size(); }

    public static void tick(float t) {
        if (active.size() != 1) throw new AssertionError("Expected one animator, found " + active.size());
        tick(0, t);
    }

    public static void tick(int index, float t) {
        var anim = active.get(index);
        anim.fraction = t;
        anim.update.onAnimationUpdate(anim);
        if (t == 1f) anim.cancel();
    }
}
