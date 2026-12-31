package android.webkit;

public class ConsoleMessage {
    public enum MessageLevel { LOG }

    private final String message;
    public ConsoleMessage(String message, String source, int line, MessageLevel level) {
        this.message = message;
    }
    public String message() { return message; }
}
