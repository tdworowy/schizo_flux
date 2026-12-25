#property strict
#property version "1.00"
#property description "Milestone 0 diagnostic connectivity spike. No trading operations."

const string BRIDGE_HOST = "127.0.0.1";
const uint BRIDGE_PORT = 8765;
const int MAX_FRAME_BYTES = 65536;

int g_socket = INVALID_HANDLE;
ulong g_next_attempt = 0;
ulong g_hello_time = 0;
uint g_sequence = 0;
string g_message_id = "";
string g_status = "disconnected";
bool g_ack_received = false;
uchar g_reply[];

void SetStatus(const string status)
{
   if(g_status != status)
      Print("Rust bridge: ", status);
   g_status = status;
   Comment("Rust bridge: ", g_status);
}

void CloseConnection()
{
   if(g_socket != INVALID_HANDLE)
      SocketClose(g_socket);
   g_socket = INVALID_HANDLE;
   g_ack_received = false;
   ArrayResize(g_reply, 0);
   g_next_attempt = GetTickCount64() + 5000;
   SetStatus("disconnected");
}

string JsonQuote(const string value)
{
   string result = "\"";
   for(int i = 0; i < StringLen(value); i++)
   {
      ushort c = StringGetCharacter(value, i);
      if(c == 34) result += "\\\"";
      else if(c == 92) result += "\\\\";
      else if(c < 32) result += StringFormat("\\u%04x", (int)c);
      else result += ShortToString(c);
   }
   return result + "\"";
}

string TradeMode()
{
   switch((ENUM_ACCOUNT_TRADE_MODE)AccountInfoInteger(ACCOUNT_TRADE_MODE))
   {
      case ACCOUNT_TRADE_MODE_DEMO: return "demo";
      case ACCOUNT_TRADE_MODE_CONTEST: return "contest";
      case ACCOUNT_TRADE_MODE_REAL: return "real";
   }
   return "unknown";
}

string MarginMode()
{
   switch((ENUM_ACCOUNT_MARGIN_MODE)AccountInfoInteger(ACCOUNT_MARGIN_MODE))
   {
      case ACCOUNT_MARGIN_MODE_RETAIL_NETTING: return "netting";
      case ACCOUNT_MARGIN_MODE_EXCHANGE: return "exchange";
      case ACCOUNT_MARGIN_MODE_RETAIL_HEDGING: return "hedging";
   }
   return "unknown";
}

bool SendHello()
{
   g_sequence++;
   g_message_id = StringFormat("ea-%I64d-%I64u-%u", ChartID(), GetTickCount64(), g_sequence);
   string payload = "{\"terminal_connected\":" +
      (TerminalInfoInteger(TERMINAL_CONNECTED) ? "true" : "false") +
      ",\"server\":" + JsonQuote(AccountInfoString(ACCOUNT_SERVER)) +
      ",\"trade_mode\":" + JsonQuote(TradeMode()) +
      ",\"margin_mode\":" + JsonQuote(MarginMode()) +
      ",\"currency\":" + JsonQuote(AccountInfoString(ACCOUNT_CURRENCY)) + "}";
   long timestamp = (long)TimeGMT() * 1000;
   string message = "{\"protocol_version\":1,\"message_id\":" + JsonQuote(g_message_id) +
      ",\"correlation_id\":null,\"message_type\":\"hello\",\"sent_at_unix_ms\":" +
      IntegerToString(timestamp) + ",\"payload\":" + payload + "}\n";
   uchar bytes[];
   int length = StringToCharArray(message, bytes, 0, WHOLE_ARRAY, CP_UTF8);
   if(length <= 1)
   {
      Print("Rust bridge: hello encoding failed");
      return false;
   }
   // A partial send ends this attempt, so a later connection starts a fresh frame.
   ResetLastError();
   int sent = SocketSend(g_socket, bytes, (uint)(length - 1));
   if(sent != length - 1)
   {
      PrintFormat("Rust bridge: hello send failed, bytes=%d/%d, error=%d",
                  sent, length - 1, GetLastError());
      return false;
   }
   return true;
}

// Small JSON reader for the acknowledgement envelope. It consumes complete
// values, including nested objects and escaped strings.
void SkipSpace(const string s, int &p)
{
   while(p < StringLen(s))
   {
      ushort c = StringGetCharacter(s, p);
      if(c != 32 && c != 9 && c != 10 && c != 13) break;
      p++;
   }
}

int HexDigit(const ushort c)
{
   if(c >= 48 && c <= 57) return (int)c - 48;
   if(c >= 65 && c <= 70) return (int)c - 55;
   if(c >= 97 && c <= 102) return (int)c - 87;
   return -1;
}

bool ReadJsonString(const string s, int &p, string &value)
{
   SkipSpace(s, p);
   if(p >= StringLen(s) || StringGetCharacter(s, p++) != 34) return false;
   value = "";
   while(p < StringLen(s))
   {
      ushort c = StringGetCharacter(s, p++);
      if(c == 34) return true;
      if(c < 32) return false;
      if(c != 92) { value += ShortToString(c); continue; }
      if(p >= StringLen(s)) return false;
      ushort e = StringGetCharacter(s, p++);
      if(e == 34 || e == 92 || e == 47) value += ShortToString(e);
      else if(e == 98) value += ShortToString(8);
      else if(e == 102) value += ShortToString(12);
      else if(e == 110) value += ShortToString(10);
      else if(e == 114) value += ShortToString(13);
      else if(e == 116) value += ShortToString(9);
      else if(e == 117)
      {
         if(p + 4 > StringLen(s)) return false;
         int code = 0;
         for(int j = 0; j < 4; j++)
         {
            int digit = HexDigit(StringGetCharacter(s, p++));
            if(digit < 0) return false;
            code = code * 16 + digit;
         }
         value += ShortToString((ushort)code);
      }
      else return false;
   }
   return false;
}

bool SkipJsonNumber(const string s, int &p)
{
   int length = StringLen(s);
   if(p < length && StringGetCharacter(s, p) == 45) p++;
   if(p >= length) return false;
   ushort first = StringGetCharacter(s, p);
   if(first == 48) p++;
   else
   {
      if(first < 49 || first > 57) return false;
      do { p++; }
      while(p < length && StringGetCharacter(s, p) >= 48 && StringGetCharacter(s, p) <= 57);
   }
   if(p < length && StringGetCharacter(s, p) == 46)
   {
      p++;
      int start = p;
      while(p < length && StringGetCharacter(s, p) >= 48 && StringGetCharacter(s, p) <= 57) p++;
      if(p == start) return false;
   }
   if(p < length && (StringGetCharacter(s, p) == 69 || StringGetCharacter(s, p) == 101))
   {
      p++;
      if(p < length && (StringGetCharacter(s, p) == 43 || StringGetCharacter(s, p) == 45)) p++;
      int start = p;
      while(p < length && StringGetCharacter(s, p) >= 48 && StringGetCharacter(s, p) <= 57) p++;
      if(p == start) return false;
   }
   return true;
}

bool SkipJsonValue(const string s, int &p, const int depth)
{
   if(depth > 32) return false;
   SkipSpace(s, p);
   if(p >= StringLen(s)) return false;
   ushort c = StringGetCharacter(s, p);
   string unused;
   if(c == 34) return ReadJsonString(s, p, unused);
   if(c == 123 || c == 91)
   {
      ushort end = (c == 123 ? 125 : 93);
      p++;
      SkipSpace(s, p);
      if(p < StringLen(s) && StringGetCharacter(s, p) == end) { p++; return true; }
      while(p < StringLen(s))
      {
         if(c == 123)
         {
            if(!ReadJsonString(s, p, unused)) return false;
            SkipSpace(s, p);
            if(p >= StringLen(s) || StringGetCharacter(s, p++) != 58) return false;
         }
         if(!SkipJsonValue(s, p, depth + 1)) return false;
         SkipSpace(s, p);
         if(p >= StringLen(s)) return false;
         ushort separator = StringGetCharacter(s, p++);
         if(separator == end) return true;
         if(separator != 44) return false;
      }
      return false;
   }
   string literals[] = {"true", "false", "null"};
   for(int i = 0; i < ArraySize(literals); i++)
   {
      int n = StringLen(literals[i]);
      if(StringSubstr(s, p, n) == literals[i]) { p += n; return true; }
   }
   return SkipJsonNumber(s, p);
}

bool ParseAck(const string s)
{
   int p = 0;
   bool version_ok = false, type_ok = false, correlation_ok = false, payload_seen = false;
   SkipSpace(s, p);
   if(p >= StringLen(s) || StringGetCharacter(s, p++) != 123) return false;
   while(p < StringLen(s))
   {
      string key, value;
      if(!ReadJsonString(s, p, key)) return false;
      SkipSpace(s, p);
      if(p >= StringLen(s) || StringGetCharacter(s, p++) != 58) return false;
      SkipSpace(s, p);
      if(key == "message_type" || key == "correlation_id")
      {
         if(!ReadJsonString(s, p, value)) return false;
         if(key == "message_type") type_ok = (value == "hello_ack");
         else correlation_ok = (value == g_message_id);
      }
      else
      {
         int start = p;
         if(!SkipJsonValue(s, p, 0)) return false;
         if(key == "protocol_version") version_ok = (StringSubstr(s, start, p - start) == "1");
         if(key == "payload") payload_seen = true;
      }
      SkipSpace(s, p);
      if(p >= StringLen(s)) return false;
      ushort separator = StringGetCharacter(s, p++);
      if(separator == 125)
      {
         SkipSpace(s, p);
         return p == StringLen(s) && version_ok && type_ok && correlation_ok && payload_seen;
      }
      if(separator != 44) return false;
   }
   return false;
}

void PollAck()
{
   uint available = SocketIsReadable(g_socket);
   if(available > 0)
   {
      uchar chunk[];
      uint amount = (available > 4096 ? 4096 : available);
      int count = SocketRead(g_socket, chunk, amount, 100);
      if(count <= 0)
      {
         PrintFormat("Rust bridge: acknowledgement read failed, error=%d", GetLastError());
         CloseConnection();
         return;
      }
      for(int i = 0; i < count; i++)
      {
         if(chunk[i] == 10)
         {
            string frame = CharArrayToString(g_reply, 0, ArraySize(g_reply), CP_UTF8);
            if(!ParseAck(frame))
            {
               Print("Rust bridge: invalid acknowledgement");
               CloseConnection();
               return;
            }
            g_ack_received = true;
            SetStatus("connected; diagnostic acknowledgement received");
            return;
         }
         int size = ArraySize(g_reply);
         if(size >= MAX_FRAME_BYTES) { CloseConnection(); return; }
         ArrayResize(g_reply, size + 1);
         g_reply[size] = chunk[i];
      }
   }
   if(!g_ack_received && GetTickCount64() - g_hello_time > 5000)
   {
      Print("Rust bridge: acknowledgement timed out");
      CloseConnection();
   }
}

int OnInit()
{
   if(!EventSetTimer(1))
   {
      PrintFormat("Rust bridge: timer initialization failed, error=%d", GetLastError());
      return INIT_FAILED;
   }
   Print("Rust bridge: EA initialized");
   SetStatus("disconnected");
   return INIT_SUCCEEDED;
}

void OnTimer()
{
   if(g_socket == INVALID_HANDLE)
   {
      if(GetTickCount64() < g_next_attempt) return;
      ResetLastError();
      g_socket = SocketCreate();
      if(g_socket == INVALID_HANDLE)
      {
         PrintFormat("Rust bridge: socket creation failed, error=%d", GetLastError());
         CloseConnection();
         return;
      }
      ResetLastError();
      if(!SocketConnect(g_socket, BRIDGE_HOST, BRIDGE_PORT, 1000))
      {
         PrintFormat("Rust bridge: connection failed, error=%d", GetLastError());
         CloseConnection();
         return;
      }
      if(!SendHello())
      {
         CloseConnection();
         return;
      }
      g_hello_time = GetTickCount64();
      SetStatus("transport connected; awaiting acknowledgement");
   }
   if(!SocketIsConnected(g_socket)) { CloseConnection(); return; }
   if(!g_ack_received) PollAck();
}

void OnDeinit(const int reason)
{
   EventKillTimer();
   CloseConnection();
   Comment("");
}
