package fixture;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/** Arrays of a class keep their type: casts, `toArray(T[])` and `Arrays.copyOf`. */
public final class TypedArrays {
    private TypedArrays() {}

    static class Animal {
        final int legs;

        Animal(int legs) {
            this.legs = legs;
        }
    }

    static final class Dog extends Animal {
        Dog() {
            super(4);
        }
    }

    static final class Bird extends Animal {
        Bird() {
            super(2);
        }
    }

    public static int casts(int which) {
        Object array = switch (Math.floorMod(which, 4)) {
            case 0 -> new Dog[2];
            case 1 -> new Animal[1];
            case 2 -> new Bird[3];
            default -> new int[1];
        };
        int result = 0;
        if (array instanceof Animal[]) result += 1;
        if (array instanceof Dog[]) result += 10;
        if (array instanceof Object[]) result += 100;
        try {
            Animal[] animals = (Animal[]) array;
            result += animals.length * 1000;
        } catch (ClassCastException e) {
            result += 9000;
        }
        return result;
    }

    public static int listToArray(int count) {
        List<Animal> animals = new ArrayList<>();
        for (int i = 0; i < Math.floorMod(count, 5); i++) {
            animals.add(i % 2 == 0 ? new Dog() : new Bird());
        }
        Animal[] small = animals.toArray(new Animal[0]);
        Animal[] big = animals.toArray(new Animal[6]);
        int legs = 0;
        for (Animal animal : small) {
            legs += animal.legs;
        }
        return legs * 100 + small.length * 10 + (big[animals.size()] == null ? 1 : 0);
    }

    public static int copies(int length) {
        Dog[] dogs = {new Dog(), new Dog()};
        Dog[] copy = Arrays.copyOf(dogs, Math.floorMod(length, 4));
        int nulls = 0;
        for (Dog dog : copy) {
            if (dog == null) nulls++;
        }
        return copy.length * 10 + nulls;
    }
}
