package fixture;

public final class Monitors {
    private static int total;
    // shortcut: `new Object()` is not compiled yet, so the lock is an object of the fixture.
    private static final Account LOCK = new Account();

    static final class Account {
        int balance;
        synchronized void deposit(int amount) { balance += amount; }
        static synchronized int twice(int n) { return n * 2; }
    }

    /** Nested blocks, a synchronized method and a static synchronized one. */
    public static int lockedCount(int n) {
        Account account = new Account();
        synchronized (account) {
            synchronized (account) {
                account.deposit(n);
            }
        }
        synchronized (Monitors.class) {
            account.deposit(Account.twice(n));
        }
        return account.balance;
    }

    /** `monitorenter` on null is a NullPointerException. */
    public static int lockedNull(int n) {
        Account account = (n & 1) == 0 ? new Account() : null;
        synchronized (account) {
            return n;
        }
    }

    /** An exception leaves the block through javac's handler, which exits the monitor. */
    public static int lockedThrow(int n) {
        try {
            synchronized (LOCK) {
                if (n < 0) {
                    throw new IllegalStateException();
                }
                total = n;
            }
        } catch (IllegalStateException e) {
            return -1;
        }
        return n;
    }
}
