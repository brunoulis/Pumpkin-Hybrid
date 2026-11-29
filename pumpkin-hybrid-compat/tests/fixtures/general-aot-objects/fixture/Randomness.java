package fixture;

import java.util.Random;

/** A subclass of `Random` with static helpers, as ForgeEndertech's `CommonMath.Random`. */
public final class Randomness {
    private Randomness() {}

    static class Seeded extends Random {
        Seeded(long seed) {
            super(seed);
        }

        static int twice(Random random) {
            return random.nextInt(10) * 2;
        }
    }

    static final Seeded SHARED = new Seeded(42);

    public static int draws(long seed) {
        Seeded random = new Seeded(seed);
        return random.nextInt(1000) * 7 + Seeded.twice(random) + (random.nextBoolean() ? 1 : 0);
    }

    public static long shared(int which) {
        return new Seeded(which).nextLong() ^ SHARED.getClass().getSimpleName().length();
    }
}
