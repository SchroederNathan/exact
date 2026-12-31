package android.webkit;

public class WebChromeClient {
    public boolean onConsoleMessage(ConsoleMessage message) { return false; }
    public boolean onCreateWindow(WebView view, boolean dialog, boolean gesture, android.os.Message asked) {
        return false;
    }
    public void onReceivedTitle(WebView view, String title) {}
}
