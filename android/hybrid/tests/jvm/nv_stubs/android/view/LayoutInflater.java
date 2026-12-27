package android.view;

import android.content.Context;
import android.widget.TextView;

/** Every layout it opens is one text. */
public class LayoutInflater {
    private final Context context;
    private LayoutInflater(Context context) { this.context = context; }
    public static LayoutInflater from(Context context) { return new LayoutInflater(context); }
    public View inflate(int layout, ViewGroup parent, boolean attach) { return new TextView(context); }
}
