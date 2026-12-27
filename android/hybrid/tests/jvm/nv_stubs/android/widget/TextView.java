package android.widget;

import android.content.Context;
import android.graphics.drawable.Drawable;
import android.util.AttributeSet;
import android.view.View;

public class TextView extends View {
    private CharSequence text = "";
    public TextView(Context context) { super(context); }
    public TextView(Context context, AttributeSet attributes, int style) { super(context); }
    public CharSequence getText() { return text; }
    public final void setText(CharSequence value) { text = value; }
    public int getHighlightColor() { return 0x6633b5e5; }
    public Drawable getTextSelectHandleLeft() { return new Drawable(); }
    public Drawable getTextSelectHandleRight() { return new Drawable(); }
}
