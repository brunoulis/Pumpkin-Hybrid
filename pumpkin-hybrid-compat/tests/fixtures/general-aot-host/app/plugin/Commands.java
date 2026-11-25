package plugin;

import srv.Player;
import srv.Sender;

public final class Commands {
    public static boolean greet(Sender sender, String label) {
        if (!sender.hasPermission("greet." + label)) {
            sender.sendMessage("No permission for " + label);
            return false;
        }
        sender.sendMessage("Hello " + sender.getName() + " from /" + label);
        return true;
    }

    /** The server returns the same object for the same handle: `==` holds as in Java. */
    public static int target(Player player, int bonus) {
        Player target = player.getTarget();
        target.sendMessage("Level " + (player.getLevel() + bonus));
        target.teleport(player, bonus, player.getSeen());
        return target == player.getTarget() ? 1 : 0;
    }

    /** Throws NullPointerException for a null sender. */
    public static int named(Sender sender, String suffix) {
        return (sender.getName() + suffix).length();
    }

    public static long seen(Player player, long factor) {
        return player.getSeen() * factor + player.getName().hashCode();
    }
}
