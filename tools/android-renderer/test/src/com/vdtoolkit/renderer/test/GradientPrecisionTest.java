package com.vdtoolkit.renderer.test;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.drawable.Drawable;
import android.os.Build;
import android.test.InstrumentationTestCase;

import java.io.File;
import java.io.FileOutputStream;

/**
 * Renders the two gradients whose geometry f32 arithmetic cannot work out,
 * each as converted and as the optimized spelling that ships.
 *
 * Both used to be painted with their last stop. The lowering now works them
 * out in f64 and writes numbers at the edge of what a drawable holds: a group
 * scaled by 0.001 around a path twenty-four thousand units tall, and a gradient end
 * point at 1e25. This checks that Android draws those numbers as the SVG
 * renders.
 */
public final class GradientPrecisionTest extends InstrumentationTestCase {
    private static final int SIZE = 240;
    private static final int INNER = 0xFF159A55;
    private static final int OUTER = 0xFFC52A54;

    public void testThinEllipseKeepsItsBand() throws Exception {
        if (Build.VERSION.SDK_INT < 24) return;

        Bitmap converted = render("elliptical_thin");
        Bitmap optimized = render("elliptical_thin_optimized");
        save("elliptical-thin", converted, optimized);

        assertBand("converted", converted);
        assertBand("optimized", optimized);
    }

    public void testFineGroupScaleKeepsTheCanvas() throws Exception {
        if (Build.VERSION.SDK_INT < 24) return;

        Bitmap converted = render("elliptical_fine_scale");
        Bitmap optimized = render("elliptical_fine_scale_optimized");
        save("elliptical-fine-scale", converted, optimized);

        assertBand("converted", converted);
        assertBand("optimized", optimized);
    }

    public void testLongLinearGradientPaintsItsFirstStop() throws Exception {
        if (Build.VERSION.SDK_INT < 24) return;

        Bitmap converted = render("long_linear_gradient");
        Bitmap optimized = render("long_linear_gradient_optimized");
        save("long-linear-gradient", converted, optimized);

        // The canvas covers 24 units of an axis 1e25 long, so every pixel is
        // the first stop. The last stop, or nothing, is a wrong render.
        for (Bitmap bitmap : new Bitmap[] {converted, optimized}) {
            for (int y = 0; y < SIZE; y++) {
                for (int x = 0; x < SIZE; x++) {
                    assertColor("pixel at " + x + "," + y, bitmap.getPixel(x, y), INNER);
                }
            }
        }
    }

    /**
     * At ten pixels to a unit the inner band is rows 100 to 140 and reaches
     * both sides of the canvas; every other row is the outer band. A group
     * scale that is too large stretches the inner band over the canvas, and a
     * short axis that collapses loses it.
     */
    private void assertBand(String label, Bitmap bitmap) {
        for (int x : new int[] {12, SIZE / 2, SIZE - 12}) {
            assertColor(label + " band at x=" + x, bitmap.getPixel(x, SIZE / 2), INNER);
            assertColor(label + " band top at x=" + x, bitmap.getPixel(x, 105), INNER);
            assertColor(label + " band bottom at x=" + x, bitmap.getPixel(x, 135), INNER);
            assertColor(label + " above the band at x=" + x, bitmap.getPixel(x, 85), OUTER);
            assertColor(label + " below the band at x=" + x, bitmap.getPixel(x, 155), OUTER);
        }
        assertColor(label + " top edge", bitmap.getPixel(SIZE / 2, 10), OUTER);
        assertColor(label + " bottom edge", bitmap.getPixel(SIZE / 2, SIZE - 10), OUTER);
    }

    private void assertColor(String message, int actual, int expected) {
        assertTrue(message + ": expected #" + Integer.toHexString(expected)
                        + ", actual #" + Integer.toHexString(actual),
                Math.abs(Color.red(expected) - Color.red(actual)) <= 2
                        && Math.abs(Color.green(expected) - Color.green(actual)) <= 2
                        && Math.abs(Color.blue(expected) - Color.blue(actual)) <= 2
                        && Math.abs(Color.alpha(expected) - Color.alpha(actual)) <= 2);
    }

    /** Writes the two renders side by side so they can be looked at. */
    private void save(String name, Bitmap converted, Bitmap optimized) throws Exception {
        int gap = 16;
        int labelStrip = 40;
        Bitmap sheet = Bitmap.createBitmap(
                SIZE * 2 + gap * 3, SIZE + gap * 2 + labelStrip, Bitmap.Config.ARGB_8888);
        Canvas canvas = new Canvas(sheet);
        canvas.drawColor(0xFF202124);
        canvas.drawBitmap(converted, gap, gap + labelStrip, null);
        canvas.drawBitmap(optimized, gap * 2 + SIZE, gap + labelStrip, null);

        Paint text = new Paint(Paint.ANTI_ALIAS_FLAG);
        text.setColor(Color.WHITE);
        text.setTextSize(22);
        canvas.drawText("convert", gap, gap + 26, text);
        canvas.drawText("convert --optimize", gap * 2 + SIZE, gap + 26, text);

        File directory = new File(
                getInstrumentation().getTargetContext().getExternalFilesDir(null), "screenshots");
        assertTrue("could not create " + directory, directory.isDirectory() || directory.mkdirs());
        File file = new File(directory, name + "-api" + Build.VERSION.SDK_INT + ".png");
        FileOutputStream stream = new FileOutputStream(file);
        try {
            assertTrue(sheet.compress(Bitmap.CompressFormat.PNG, 100, stream));
        } finally {
            stream.close();
        }
    }

    @SuppressWarnings("deprecation")
    private Bitmap render(String name) {
        int id = getInstrumentation().getTargetContext().getResources()
                .getIdentifier(name, "drawable", "com.vdtoolkit.renderer");
        assertTrue("missing drawable resource " + name, id != 0);
        Drawable drawable = getInstrumentation().getTargetContext().getResources().getDrawable(id);
        Bitmap bitmap = Bitmap.createBitmap(SIZE, SIZE, Bitmap.Config.ARGB_8888);
        drawable.setBounds(0, 0, SIZE, SIZE);
        drawable.draw(new Canvas(bitmap));
        return bitmap;
    }
}
