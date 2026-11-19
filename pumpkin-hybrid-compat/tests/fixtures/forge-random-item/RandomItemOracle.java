import java.util.Random;

class RandomItemOracle {
    public static void main(String[] args) {
        var random = new Random(20261119L);
        var limits = new int[] {1, 16, 64, 0, 99};
        draw(random, limits, 10, 64);
        draw(random, limits, 10, 1);
        // This seed forces the first 31-bit sample to be rejected by nextInt(3).
        draw(new Random(186643064605892L), new int[] {64, 64, 64}, 5, 64);
    }

    private static void draw(Random random, int[] limits, int count, int maxStack) {
        for (int i = 0; i < count; i++) {
            int item = random.nextInt(limits.length);
            int amount = 1 + random.nextInt(Math.max(1, Math.min(maxStack, limits[item])));
            System.out.printf("[%d, %d], ", item, amount);
        }
        System.out.println();
    }
}
