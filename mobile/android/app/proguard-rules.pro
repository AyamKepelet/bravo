# Keep WebView JS/Android callbacks intact under R8
-keepclassmembers class * {
    @android.webkit.JavascriptInterface <methods>;
}
