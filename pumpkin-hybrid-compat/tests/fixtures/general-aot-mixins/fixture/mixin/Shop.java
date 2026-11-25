package fixture.mixin;

/** A target for the injectors that act on calls and returns. */
public class Shop {
    static int records;

    static int base(int n) { return n + 1; }

    static void record(int n) { records += n; }

    public static int price(int n) { return base(n); }

    public static int total(int a, int b) { return Math.max(a, b); }

    public static int tax(int n) { return n / 10; }

    public static int discounted(int n) { return base(n) - 2; }

    public static int wrapped(int n) { return base(n); }

    public static int audited(int n) {
        record(n);
        return n * 3;
    }
}
