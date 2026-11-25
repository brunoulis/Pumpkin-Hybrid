package fixture;

public final class Enums {
    enum Compass { NORTH, EAST, SOUTH, WEST;
        Compass turn() { return values()[(ordinal() + 1) % 4]; }
    }

    enum Planet {
        MERCURY(3, 2), VENUS(5, 6), EARTH(6, 6) {
            @Override public String toString() { return "home"; }
        };
        final int mass;
        final int radius;
        Planet(int mass, int radius) { this.mass = mass; this.radius = radius; }
        int gravity() { return mass * 10 / radius; }
    }

    private static Compass pick(int n) {
        return Compass.values()[Math.floorMod(n, 4)];
    }

    public static int compass(int n) {
        return pick(n).ordinal() * 10 + pick(n).turn().ordinal();
    }

    public static int named(int n) {
        return pick(n).name().hashCode() + Planet.values()[Math.floorMod(n, 3)].toString().length();
    }

    public static int compared(int a, int b) {
        return pick(a).compareTo(pick(b)) + (pick(a) == pick(b) ? 100 : 0) + (pick(a).equals(pick(b)) ? 1000 : 0);
    }

    public static int switched(int n) {
        return switch (pick(n)) {
            case NORTH -> 7;
            case EAST -> 11;
            case SOUTH -> 13;
            case WEST -> 17;
        };
    }

    public static int planets(int n) {
        int total = 0;
        for (Planet planet : Planet.values()) {
            total += planet.gravity() * (planet.ordinal() + n);
        }
        return total;
    }

    /** `values()` gives a fresh copy each time. */
    public static int valuesCopy(int n) {
        Compass[] copy = Compass.values();
        copy[0] = Compass.WEST;
        return Compass.values()[0].ordinal() + copy[0].ordinal() + (copy != Compass.values() ? 10 : 0) + n;
    }

    /** A `switch` over another file's enum: javac's `Enums$1.$SwitchMap$fixture$Season`. */
    public static int seasons(int n) {
        Season season = Season.values()[Math.floorMod(n, 4)];
        switch (season) {
            case WINTER: return 1;
            case SUMMER: return 2;
            default: return season.ordinal() * 5;
        }
    }
}
