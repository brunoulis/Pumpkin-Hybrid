package fixture;

import java.text.DecimalFormat;
import java.text.DecimalFormatSymbols;
import java.util.Locale;

/** A configuration writer's number format, letters and digits, and the line separator. */
public final class Formats {
    private Formats() {}

    private static final DecimalFormat VALUE = new DecimalFormat("0", DecimalFormatSymbols.getInstance(Locale.ENGLISH));

    /** The text's hash: the harness compares numbers. */
    public static int format(double value, int digits) {
        VALUE.setMaximumFractionDigits(Math.floorMod(digits, 8));
        return VALUE.format(value).hashCode();
    }

    public static int letterOrDigit(int c) {
        return (Character.isLetterOrDigit(c) ? 1 : 0) + (Character.isLetterOrDigit((char) c) ? 2 : 0);
    }

    public static int lines(int count) {
        return ("a" + System.getProperty("line.separator")).repeat(Math.floorMod(count, 3)).hashCode();
    }
}
