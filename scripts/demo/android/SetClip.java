// Puts text on the Android clipboard from `adb shell`, so text that `input text`
// cannot type (Japanese, emoji) can be pasted with KEYCODE_PASTE.
// Runs as the shell user through app_process; the same route scrcpy uses.
//   CLASSPATH=/data/local/tmp/setclip.dex app_process / SetClip <base64 of UTF-8 text>
import android.content.ClipData;
import android.os.IBinder;
import java.lang.reflect.Method;

public class SetClip {
  public static void main(String[] args) throws Exception {
    String text = new String(android.util.Base64.decode(args[0], android.util.Base64.DEFAULT), "UTF-8");
    IBinder binder = (IBinder) Class.forName("android.os.ServiceManager")
        .getMethod("getService", String.class).invoke(null, "clipboard");
    Object clipboard = Class.forName("android.content.IClipboard$Stub")
        .getMethod("asInterface", IBinder.class).invoke(null, binder);
    ClipData clip = ClipData.newPlainText("text", text);
    // The signature grew over Android versions: (clip, callingPackage[, attributionTag], userId[, deviceId]).
    for (Method m : clipboard.getClass().getMethods()) {
      if (!m.getName().equals("setPrimaryClip")) continue;
      Class<?>[] types = m.getParameterTypes();
      Object[] values = new Object[types.length];
      values[0] = clip;
      boolean packageSet = false;
      for (int i = 1; i < types.length; i++) {
        if (types[i] == String.class) {
          values[i] = packageSet ? null : "com.android.shell";
          packageSet = true;
        } else if (types[i] == int.class) {
          values[i] = 0;
        }
      }
      m.invoke(clipboard, values);
      System.out.println("ok");
      return;
    }
    throw new IllegalStateException("IClipboard.setPrimaryClip not found");
  }
}
