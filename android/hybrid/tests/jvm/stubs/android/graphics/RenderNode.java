package android.graphics;

/** Keep the display-list geometry used by the host cache tests. */
public final class RenderNode {
    private int width;
    private int height;
    private float x;
    private float y;
    private boolean recorded;
    private float scaleX = 1f;
    private float scaleY = 1f;
    private float alpha = 1f;

    public float getScaleX() { return scaleX; }
    public float getScaleY() { return scaleY; }
    public float getAlpha() { return alpha; }
    public void discardDisplayList() { recorded = false; }

    public boolean setScaleX(float value) {
        boolean changed = scaleX != value;
        scaleX = value;
        return changed;
    }

    public boolean setScaleY(float value) {
        boolean changed = scaleY != value;
        scaleY = value;
        return changed;
    }

    public boolean setAlpha(float value) {
        boolean changed = alpha != value;
        alpha = value;
        return changed;
    }

    public RenderNode(String name) {}

    public int getWidth() { return width; }
    public int getHeight() { return height; }
    public float getTranslationX() { return x; }
    public float getTranslationY() { return y; }
    public boolean hasDisplayList() { return recorded; }

    public boolean setPosition(int l, int t, int r, int b) {
        boolean changed = width != r - l || height != b - t;
        width = r - l;
        height = b - t;
        return changed;
    }

    public boolean setTranslationX(float value) {
        boolean changed = x != value;
        x = value;
        return changed;
    }

    public boolean setTranslationY(float value) {
        boolean changed = y != value;
        y = value;
        return changed;
    }

    public RecordingCanvas beginRecording(int w, int h) {
        if (width != w || height != h) throw new AssertionError("wrong recording bounds");
        recorded = false;
        return new RecordingCanvas();
    }

    public void endRecording() { recorded = true; }
}
