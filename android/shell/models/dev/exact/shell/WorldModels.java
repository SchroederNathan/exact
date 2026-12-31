package dev.exact.shell;

/** Model operations for a worker that owns a converted bundle. */
public final class WorldModels {
    private WorldModels() {}

    private static native long acquire(long surface);
    private static native String submit(long worker, String place, byte[] bundle);

    /** Wait for the frame that encodes the change. Never call on the UI or frame thread. */
    public static boolean send(ExactWorldSurface surface, String place, byte[] bundle) {
        if (surface == null) {
            throw new IllegalArgumentException("Supply the mounted world surface.");
        }
        if (place == null || place.isEmpty()) {
            throw new IllegalArgumentException("Name a model place reserved by the game.");
        }
        long worker;
        synchronized (surface.handleLock) {
            worker = surface.destroyed || !surface.ready || surface.handle == 0
                    ? 0 : acquire(surface.handle);
        }
        if (worker == 0) {
            throw new IllegalStateException("Wait for a world with model places to be ready.");
        }
        String error = submit(worker, place, bundle);
        if (error != null) throw new IllegalStateException(error);
        return bundle != null;
    }
}
