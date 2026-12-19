package android.widget;

import android.content.Context;

public final class EdgeEffect {
    private final Context context;
    private boolean active;

    public EdgeEffect(Context context) { this.context = context; }
    public void onPull(float distance) {
        active = true;
        context.edgePulls++;
    }
    public void finish() { active = false; }
    public void onRelease() {
        finish();
        context.edgeReleases++;
    }
    public boolean isFinished() { return !active; }
}
