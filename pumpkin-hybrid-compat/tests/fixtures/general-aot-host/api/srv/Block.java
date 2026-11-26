package srv;

/** A server class a plugin extends, like Minecraft's `Block`. */
public class Block implements pumpkin.Host {
    public Block(int strength) {}

    public void fallOn(World world, Entity entity, double distance) {}
}
