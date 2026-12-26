package android.widget;

import android.content.Context;
import android.view.MotionEvent;

public class EditText extends TextView {
    public EditText(Context context) { super(context); }
    public boolean canScrollVertically(int direction) { return false; }
    private int gravity;
    private float letterSpacing;
    public int getGravity() { return gravity; }
    public void setGravity(int gravity) { this.gravity = gravity; }
    public float getLetterSpacing() { return letterSpacing; }
    public void setLetterSpacing(float spacing) { letterSpacing = spacing; }
    public void setTextSize(int unit, float size) {}
    public void setTypeface(android.graphics.Typeface face) {}
    public void setTextColor(int color) {}
    public void setHintTextColor(int color) {}
    public void setBackground(android.graphics.drawable.Drawable background) {}
    public void setPadding(int left, int top, int right, int bottom) {}
    public android.text.InputFilter[] getFilters() { return new android.text.InputFilter[0]; }
    public int getPaddingLeft() { return 0; }
    public int getPaddingTop() { return 0; }
    public int getPaddingRight() { return 0; }
    public int getPaddingBottom() { return 0; }
    public boolean isLayoutRequested() { return true; }
    public android.text.Editable getText() { return null; }
    @Override public boolean onTouchEvent(MotionEvent event) { return true; }
}
