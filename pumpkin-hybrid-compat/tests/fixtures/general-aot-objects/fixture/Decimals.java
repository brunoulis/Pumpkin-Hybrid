package fixture;

public final class Decimals {
    public static int joined(double d, float f) {
        String s = "d=" + d + " f=" + f + " half=" + d / 2 + " neg=" + (-f);
        return s.hashCode() * 31 + s.length();
    }

    public static int built(double d, int i) {
        StringBuilder sb = new StringBuilder("v");
        sb.append(d).append(',').append((float) d).append(',').append(d * i).append(',').append(i / 3.0f);
        String s = sb.toString();
        return s.hashCode() ^ s.length();
    }

    public static int converted(double d, long l) {
        String s = String.valueOf(d) + Double.toString(d * 1e10) + Float.toString((float) l)
            + String.valueOf(l) + Long.toString(l) + Integer.toString((int) l) + Boolean.toString(d > 0)
            + Character.toString((char) l) + String.valueOf((float) d);
        return s.hashCode() + s.length() * 7;
    }
}
