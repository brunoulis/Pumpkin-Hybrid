package fixture;

public final class Recursion {
    static final class Node {
        final Node left;
        final Node right;
        Node(Node left, Node right) { this.left = left; this.right = right; }
        int depth() {
            return 1 + Math.max(left == null ? 0 : left.depth(), right == null ? 0 : right.depth());
        }
    }

    private static long fib(int n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }
    private static boolean even(int n) { return n == 0 || odd(n - 1); }
    private static boolean odd(int n) { return n != 0 && even(n - 1); }
    private static Node build(int n) { return n <= 0 ? null : new Node(build(n - 1), build(n / 2)); }
    private static int count(int n) { return n == 0 ? 0 : 1 + count(n - 1); }

    public static long fibonacci(int n) { return fib(n & 15); }

    public static int parity(int n) { return even(n & 127) ? 1 : 0; }

    public static int treeDepth(int n) { return build(n & 7).depth(); }

    /** Under 512 levels it runs; deeper ones are past the frontend's depth. */
    public static int deepCount(int n) { return count(n & 1023); }
}
