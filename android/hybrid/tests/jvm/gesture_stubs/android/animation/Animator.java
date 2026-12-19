package android.animation;

public abstract class Animator {
    public interface AnimatorListener {
        void onAnimationEnd(Animator animation);
    }

    private AnimatorListener end;
    public void addListener(AnimatorListener listener) { end = listener; }

    public void cancel() {
        if (end == null) return;
        var listener = end;
        end = null;
        listener.onAnimationEnd(this);
    }
}
