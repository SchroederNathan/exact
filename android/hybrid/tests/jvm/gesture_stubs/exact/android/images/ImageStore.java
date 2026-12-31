package exact.android.images;

import android.graphics.Bitmap;
import exact.android.PictureBoxes;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/** Holds a square picture for every URL but `loading` and the `missing` ones. */
public final class ImageStore {
    public int side = 100;
    public final Map<String, Integer> sides = new HashMap<>();
    public final Set<String> missing = new HashSet<>();
    public final List<String> asked = new ArrayList<>();
    /** The last size that each URL was asked for in. */
    public final Map<String, String> sizes = new HashMap<>();
    /** The URLs that the next drain reports. */
    public final List<String> ready = new ArrayList<>();

    public Bitmap getOrFetch(String url, int width, int height, int fit) {
        asked.add(url);
        sizes.put(url, width + "x" + height);
        if (url.isEmpty() || url.equals("loading") || missing.contains(url)) return null;
        int size = sides.getOrDefault(url, side);
        return Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888);
    }

    /** The URLs that the scene wants now, drawn or not. */
    public final Set<String> wanted = new HashSet<>();

    /** Has every scene walked. */
    public boolean hasAll(long revision, float scrolled) {
        return false;
    }

    public boolean syncSceneNodes(List<ImageDemandSpec> specs, long revision, float scrolled) {
        wanted.clear();
        for (var spec : specs) wanted.add(spec.getUrl());
        return false;
    }

    public PictureBoxes getBoxes$main() {
        return null;
    }

    public void setBoxes$main(PictureBoxes boxes) {}

    public void follow(List<ImageDemandSpec> specs, long revision, float scrolled) {}

    public void drainReadyUrls(List<String> into) {
        into.addAll(ready);
        ready.clear();
    }
}
