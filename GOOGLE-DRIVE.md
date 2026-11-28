# Same notes on the Mac and the tablet (Google Drive sync)

You set this up once (about 10 minutes). After that it runs by itself.

## 1. Make a Google sign-in key (free, once)

The app's **Sync with Google Drive** window has links that open each of these pages.

1. **Turn on the Google Drive API**:
   https://console.cloud.google.com/apis/library/drive.googleapis.com
   Make a project when asked, for example "Pen Notes".
2. **Set up the sign-in screen**:
   https://console.cloud.google.com/apis/credentials/consent
   - Choose **External**, give it a name, and add your own Gmail address as a **test user**.
   - Then, under **Audience**, press **Publish app**.

   While a project is in "Testing", Google ends the sign-in after 7 days, so you'd have to connect again every week. Pen Notes only asks for the `drive.file` permission, which Google counts as non-sensitive, so publishing needs no review.
3. **Create the key**:
   https://console.cloud.google.com/apis/credentials/oauthclient
   - As the type, choose **TVs and Limited Input devices**.
   - Download its JSON file.

## 2. Connect each device

1. Open **Sync with Google Drive**. It's at the bottom of the home screen's side menu, and also in the ••• menu.
2. Give the app the JSON file you downloaded:
   - **On the Mac**, the app finds it in Downloads by itself. You can also drop it on the window.
   - **On Android**, it looks in Download, once you've allowed file access.

   Then press **Use this key and connect**. (Or paste the Client ID and the Client secret instead.)
3. Google's page opens in the browser, and the sign-in code is already copied. Paste the code, choose your Google account and allow access, then go back to the app.
4. **On the tablet**, put the same JSON file in Download (by email, a USB cable or a cloud folder) and do the same. You can delete the file once you're connected.

If you build the apps yourself, you can save the JSON as `google-client.json` in the app folder instead. The key is then built into the Mac and the Android app, and on each device you only press **Connect Google Drive**. That file is in `.gitignore`. Don't publish builds made with it: everyone using them would sign in through your Google project.

## When it syncs

It syncs by itself at these moments:
- when the app opens;
- a few seconds after you write;
- when you come back to the app, and when you leave it;
- about every 45 seconds while it's open.

When nothing changed, a check is one small request and nothing is downloaded. **Sync now** in the same window does it right away.

## What syncs
- Notebooks, folders, your own symbols and the pictures you dropped in.
- Settings like dark mode or the one/two-page view stay separate on each device.
- The notes go in a "Pen Notes" folder in your Google Drive. The app only has the `drive.file` permission, so it can see the files it made itself and never your other Drive files. (Google does not allow the hidden app folder, `drive.appdata`, with this sign-in-by-code flow.)
- If you change the same notebook on both devices before they sync, the later change wins for that notebook.
