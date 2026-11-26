package srv;

public class World implements pumpkin.Host {
    public static World OVERWORLD;

    /** The positions around, as Minecraft's `BlockPos.betweenClosed`: an `Iterable` of the server. */
    public Iterable<Vec> around() {
        return null;
    }
}
