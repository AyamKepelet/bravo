package com.bravo.browser;

import android.content.Context;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.util.Base64;
import android.util.TypedValue;
import android.view.Gravity;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;

/**
 * Small UI styling helpers for Bravo Mobile's dark graphite design system.
 */
public final class UiHelper {
    public static final int COLOR_FRAME = 0xFF161618;
    public static final int COLOR_SURFACE = 0xFF222225;
    public static final int COLOR_TOOLBAR = 0xFF2A2A2E;
    public static final int COLOR_ELEVATED = 0xFF333338;
    public static final int COLOR_BORDER = 0x1FFFFFFF;
    public static final int COLOR_TEXT = 0xFFECECEE;
    public static final int COLOR_MUTED = 0xFFA0A0A8;
    public static final int COLOR_SHIELD_ON = 0xFF2DD4BF;
    public static final int COLOR_PRIVATE = 0xFFA855F7;

    private UiHelper() {}

    public static int dp(Context ctx, int value) {
        return Math.round(TypedValue.applyDimension(
                TypedValue.COMPLEX_UNIT_DIP, value, ctx.getResources().getDisplayMetrics()));
    }

    public static GradientDrawable pillBg(Context ctx, int fillColor, int strokeColor, int radiusDp, int strokeDp) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(fillColor);
        d.setCornerRadius(dp(ctx, radiusDp));
        if (strokeDp > 0 && strokeColor != 0) {
            d.setStroke(dp(ctx, strokeDp), strokeColor);
        }
        return d;
    }

    public static GradientDrawable topRoundedBg(Context ctx, int fillColor, int radiusDp) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(fillColor);
        float r = dp(ctx, radiusDp);
        d.setCornerRadii(new float[]{r, r, r, r, 0f, 0f, 0f, 0f});
        return d;
    }

    public static int groupBgColor(String colorName) {
        if ("cyan".equals(colorName)) return 0xFF16333B;
        if ("crimson".equals(colorName)) return 0xFF3D1624;
        if ("violet".equals(colorName)) return 0xFF2C1D45;
        if ("emerald".equals(colorName)) return 0xFF133529;
        return 0xFF3B3019; // amber
    }

    public static int groupTextColor(String colorName) {
        if ("cyan".equals(colorName)) return 0xFF67E8F9;
        if ("crimson".equals(colorName)) return 0xFFFDA4AF;
        if ("violet".equals(colorName)) return 0xFFD8B4FE;
        if ("emerald".equals(colorName)) return 0xFF6EE7B7;
        return 0xFFFCD34D; // amber
    }

    public static TextView makeActionButton(Context ctx, String label, int bg, int textColor, int radiusDp) {
        TextView tv = new TextView(ctx);
        tv.setText(label);
        tv.setTextColor(textColor);
        tv.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        tv.setTypeface(Typeface.DEFAULT_BOLD);
        tv.setGravity(Gravity.CENTER);
        int h = dp(ctx, 12);
        int v = dp(ctx, 8);
        tv.setPadding(h, v, h, v);
        tv.setBackground(pillBg(ctx, bg, COLOR_BORDER, radiusDp, 1));
        return tv;
    }

    public static LinearLayout makeDivider(Context ctx) {
        LinearLayout line = new LinearLayout(ctx);
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, Math.max(1, dp(ctx, 1)));
        lp.topMargin = dp(ctx, 6);
        lp.bottomMargin = dp(ctx, 6);
        line.setLayoutParams(lp);
        line.setBackgroundColor(COLOR_BORDER);
        return line;
    }

    public static String loadLogoDataUri(Context ctx) {
        try (InputStream in = ctx.getAssets().open("bravo-logo.png")) {
            ByteArrayOutputStream bos = new ByteArrayOutputStream();
            byte[] buf = new byte[4096];
            int n;
            while ((n = in.read(buf)) > 0) bos.write(buf, 0, n);
            return "data:image/png;base64," + Base64.encodeToString(bos.toByteArray(), Base64.NO_WRAP);
        } catch (Exception ignored) {
            return "";
        }
    }

    public static int withAlpha(int color, int alpha) {
        return Color.argb(alpha, Color.red(color), Color.green(color), Color.blue(color));
    }
}
