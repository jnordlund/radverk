"""Private pipe protocol. MSAL's default cache lasts only for this process."""
import json
import sys
import time

try:
    import msal
except ImportError:
    sys.exit(12)

tenant, client = sys.argv[1:]
app = msal.PublicClientApplication(client, authority="https://login.microsoftonline.com/" + tenant)
flow = app.initiate_device_flow(scopes=["https://database.windows.net/.default"])
if "user_code" not in flow:
    sys.exit(1)
print("CODE " + flow["user_code"], flush=True)
result = app.acquire_token_by_device_flow(flow)
if result.get("error") in ("authorization_declined", "access_denied", "expired_token"):
    sys.exit(13)
claims = result["id_token_claims"]
print(json.dumps({
    "account": claims.get("preferred_username") or claims.get("upn"),
    "tenant": claims["tid"],
    "accessToken": result["access_token"],
    "expires_on": int(time.time()) + int(result["expires_in"]),
}))
