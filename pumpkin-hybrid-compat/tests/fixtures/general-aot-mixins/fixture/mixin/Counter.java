package fixture.mixin;

/** The target class: what Minecraft would be. */
public class Counter {
    private int count;

    public Counter(int start) {
        count = start;
    }

    public int bump(int by) {
        count += by;
        return count;
    }

    public int doubled() {
        return count * 2;
    }

    public void reset() {
        count = 0;
    }

    public int scaled(int by) {
        return count * by;
    }

    public int triple() {
        return count() * 3;
    }

    public int count() {
        return count;
    }
}
