package vec;

/** A read-only view, like joml's `Vector3fc`. */
public interface Vec2c {
    float x();
    float y();
    default float dot(Vec2c other) { return x() * other.x() + y() * other.y(); }
}
