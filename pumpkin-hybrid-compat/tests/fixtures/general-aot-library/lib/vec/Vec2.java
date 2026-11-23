package vec;

public class Vec2 implements Vec2c {
    public float x, y;
    public Vec2(float x, float y) { this.x = x; this.y = y; }
    public float x() { return x; }
    public float y() { return y; }
    public Vec2 add(Vec2c other) { return new Vec2(x + other.x(), y + other.y()); }
}
