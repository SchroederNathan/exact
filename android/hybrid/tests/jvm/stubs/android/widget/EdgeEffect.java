package android.widget;

import android.content.Context;
import android.graphics.Canvas;

/** The test supplies the frame and records which display list receives the edge. */
public abstract class EdgeEffect {
    protected EdgeEffect(Context context) {}
    public abstract boolean isFinished();
    public abstract void finish();
    public abstract void setSize(int width, int height);
    public abstract boolean draw(Canvas canvas);
}
