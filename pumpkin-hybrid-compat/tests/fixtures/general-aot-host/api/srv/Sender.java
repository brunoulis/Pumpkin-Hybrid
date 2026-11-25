package srv;

/** A server object, like Bukkit's `CommandSender`: nothing in the plugin implements it. */
public interface Sender {
    String getName();
    void sendMessage(String text);
    boolean hasPermission(String node);
}
