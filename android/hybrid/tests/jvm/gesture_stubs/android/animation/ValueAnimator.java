package android.animation;

// The test drives a single canvas animation one frame at a time.
public final class ValueAnimator extends Animator {
    public interface AnimatorUpdateListener {
        void onAnimationUpdate(ValueAnimator animation);
    }

    public static boolean enabled = true;
    private static ValueAnimator active;
    private float fraction;
    private AnimatorUpdateListener update;

    public static ValueAnimator ofFloat(float... stops) { return new ValueAnimator(); }
    public static boolean areAnimatorsEnabled() { return enabled; }
    public void addUpdateListener(AnimatorUpdateListener listener) { update = listener; }
    public float getAnimatedFraction() { return fraction; }

    public void start() {
        if (active != null) throw new AssertionError("Animation still running");
        active = this;
        tick(0f);
    }

    @Override public void cancel() {
        if (active == this) active = null;
        super.cancel();
    }

    public static void tick(float t) {
        var anim = active;
        if (anim == null) throw new AssertionError("No active animation");
        anim.fraction = t;
        anim.update.onAnimationUpdate(anim);
        if (t == 1f) anim.cancel();
    }
}
