package app;

import vec.Vec2;
import vec.Vec2c;

public final class Axes {
    static final Vec2c X = new Vec2(1, 0);
    static final Vec2c Y = new Vec2(0, 1);
    static final float[] SCALE = new float[4];
    static {
        for (int i = 0; i < SCALE.length; i++) SCALE[i] = i * 0.5f;
    }

    public static float project(float a, float b) {
        Vec2 v = new Vec2(a, b).add(X);
        return v.x() * SCALE[3] + v.y() - Y.y();
    }

    public static boolean axis(int n) {
        Vec2c pick = (n & 1) == 0 ? X : Y;
        return pick == X;
    }
}
