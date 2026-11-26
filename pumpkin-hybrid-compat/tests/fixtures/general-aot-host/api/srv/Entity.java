package srv;

public class Entity implements pumpkin.Host {
    public double fallDistance;

    public boolean isShiftKeyDown() {
        return false;
    }

    public boolean causeFallDamage(double distance, float multiplier) {
        return false;
    }

    public Vec getDeltaMovement() {
        return null;
    }

    public void setDeltaMovement(double x, double y, double z) {}
}
