package fixture;

import java.util.Random;

public final class Randoms {
    public static long seededInts(long seed) {
        Random random = new Random(seed);
        long total = 0;
        for (int i = 0; i < 20; i++) total = total * 31 + random.nextInt();
        return total;
    }

    public static long boundedInts(long seed, int bound) {
        Random random = new Random(seed);
        int b = (bound & 0x7fffffff) % 1000 + 1;
        long total = 0;
        for (int i = 0; i < 20; i++) total = total * 31 + random.nextInt(b) + random.nextInt(1 << (i % 31));
        return total;
    }

    public static long rangedInts(long seed, int origin) {
        Random random = new Random(seed);
        long total = 0;
        for (int i = 0; i < 20; i++) {
            total = total * 31 + random.nextInt(origin % 1000, origin % 1000 + 1 + i * 37)
                + random.nextInt(Integer.MIN_VALUE + i, Integer.MAX_VALUE - i);
        }
        return total;
    }

    public static long seededLongs(long seed) {
        Random random = new Random(seed);
        return random.nextLong() ^ random.nextLong() * 31;
    }

    public static double seededDoubles(long seed) {
        Random random = new Random(seed);
        return random.nextDouble() + random.nextDouble() * 1e-9;
    }

    public static float seededFloats(long seed) {
        Random random = new Random(seed);
        return random.nextFloat() + random.nextFloat() * 1e-4f;
    }

    public static int seededBooleans(long seed) {
        Random random = new Random(seed);
        int bits = 0;
        for (int i = 0; i < 30; i++) bits = bits * 2 + (random.nextBoolean() ? 1 : 0);
        return bits;
    }

    public static double gaussians(long seed) {
        Random random = new Random(seed);
        double total = 0;
        for (int i = 0; i < 7; i++) total = total * 3 + random.nextGaussian();
        return total;
    }

    /** `setSeed` restarts the sequence and drops the saved gaussian. */
    public static long reseeded(long seed) {
        Random random = new Random(1);
        random.nextGaussian();
        random.setSeed(seed);
        return Double.doubleToLongBits(random.nextGaussian()) ^ random.nextInt();
    }

    /** Throws IllegalArgumentException: the bound must be positive. */
    public static int badBound(int bound) {
        return new Random(5).nextInt(bound % 3);
    }

    /** Throws IllegalArgumentException: the origin must be below the bound. */
    public static int badRange(int origin) {
        return new Random(5).nextInt(origin % 3, 1);
    }

    /** An unseeded generator still keeps to its range. */
    public static int unseededRange(int n) {
        int value = new Random().nextInt(10);
        return value >= 0 && value < 10 ? 1 : 0;
    }

    public static double strictLog(double x) {
        return StrictMath.log(x);
    }
}
