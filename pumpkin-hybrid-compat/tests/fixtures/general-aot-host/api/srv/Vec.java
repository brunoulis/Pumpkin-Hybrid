package srv;

public class Vec implements pumpkin.Host {
    public final double x;
    public final double y;
    public final double z;

    public Vec(double x, double y, double z) {
        this.x = x;
        this.y = y;
        this.z = z;
    }
}
