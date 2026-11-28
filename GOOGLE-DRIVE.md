# Same notes on all your devices (Google Drive sync)

## Connecting a device

1. Press **Sync with Google Drive** at the bottom of the home screen. (It's also in the ••• menu.)
2. Google's page opens in the browser. Choose your Google account and allow access.
3. Pen Notes connects by itself. On a computer it comes back to the front; on Android, switch back
   to the app.

Do the same on each device, with the same Google account. Any Google account works.

## When it syncs

It syncs by itself at these moments:
- when the app opens;
- a few seconds after you write;
- when you come back to the app, and when you leave it;
- about every 45 seconds while it's open.

When nothing changed, a check is one small request and nothing is downloaded. **Sync now** in the
same window does it right away.

## What syncs

- Notebooks, folders, your own symbols and the pictures you dropped in.
- Settings like dark mode or the one/two-page view stay separate on each device.
- The notes go in a "Pen Notes" folder in your Google Drive. The app only has the `drive.file`
  permission, so it can see the files it made itself and never your other Drive files.
- If you change the same notebook on both devices before they sync, the later change wins for that
  notebook.

To stop syncing, press **Disconnect** in the same window. You can also remove Pen Notes' access at
https://myaccount.google.com/permissions.

## If you build Pen Notes yourself

The apps published by the project have their sign-in key built in. A build made from the source
code has none, so it needs a key of its own (free, about 10 minutes):

1. **Turn on the Google Drive API**:
   https://console.cloud.google.com/apis/library/drive.googleapis.com
   Make a project when asked, for example "Pen Notes".
2. **Set up the sign-in screen**:
   https://console.cloud.google.com/apis/credentials/consent
   - Choose **External** and give it a name and a support email.
   - Then, under **Audience**, press **Publish app**. Google asks for a home page and a privacy
     policy first; for a key only you use, you can instead stay in "Testing" and add your Gmail
     address as a test user.

   While a project is in "Testing", Google ends the sign-in after 7 days, so you'd have to connect
   again every week. Pen Notes only asks for the `drive.file` permission, which Google counts as
   non-sensitive, so publishing needs no review.
3. **Create the key**:
   https://console.cloud.google.com/apis/credentials/oauthclient
   - As the type, choose **Desktop app**.
   - Download its JSON file.

Then either:
- save the JSON as `google-client.json` in the app folder before building. The key is then built
  into the Mac, Linux, Windows and Android apps. That file is in `.gitignore`; or
- give the file to the app: open **Sync with Google Drive** and the app finds it in Downloads (on
  Android in Download, once file access is allowed). On a computer you can also drop it on the
  window, or paste the Client ID and the Client secret.

A key of type **TVs and Limited Input devices** works too. With it the app shows a short code
instead: Google's page opens at google.com/device, where you paste it, or type it on another phone
or computer.
