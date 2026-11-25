package srv;

public interface Player extends Sender {
    int getLevel();
    long getSeen();
    Player getTarget();
    void teleport(Player to, int x, long z);
}
