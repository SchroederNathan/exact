package android.widget;

import android.content.Context;

// Give the canvas a deterministic projected endpoint, independent of the device's friction.
public class OverScroller {
    public interface Frames {
        boolean halfway();
    }

    private final Context context;
    private int x, y, fromX, fromY;

    public OverScroller(Context context) { this.context = context; }

    public void fling(int startX, int startY, int vx, int vy, int minX, int maxX, int minY, int maxY) {
        x = Math.max(minX, Math.min(maxX, startX + vx / 4));
        y = Math.max(minY, Math.min(maxY, startY + vy / 4));
    }

    public void startScroll(int startX, int startY, int dx, int dy) {
        fromX = startX;
        fromY = startY;
        x = startX + dx;
        y = startY + dy;
    }

    // A test can pause its own scroller halfway through a glide.
    public boolean computeScrollOffset() { return true; }
    public int getCurrX() { return isFinished() ? x : (fromX + x) / 2; }
    public int getCurrY() { return isFinished() ? y : (fromY + y) / 2; }
    public float getCurrVelocity() { return 0; }
    public boolean isFinished() { return !(context instanceof Frames frames && frames.halfway()); }
    public void abortAnimation() {}
    public void forceFinished(boolean finished) {}
    public int getStartX() { return fromX; }
    public int getStartY() { return fromY; }
    public int getFinalX() { return x; }
    public int getFinalY() { return y; }
}
