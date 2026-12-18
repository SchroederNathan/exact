package android.view;

import android.content.Context;

public class ViewConfiguration {
    private final int touchSlop;
    private ViewConfiguration(int touchSlop) { this.touchSlop = touchSlop; }
    public static ViewConfiguration get(Context context) { return new ViewConfiguration(16); }
    public static int getLongPressTimeout() { return 500; }
    public int getScaledTouchSlop() { return touchSlop; }
}
