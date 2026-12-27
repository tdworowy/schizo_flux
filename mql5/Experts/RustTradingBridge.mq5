#property strict
#property version "1.00"
#property description "Read-only MT5 telemetry bridge. No trading operations."

input string InpSymbol = ""; // Exact symbol, or the chart symbol when empty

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
ulong g_last_heartbeat = 0;
ulong g_last_snapshot = 0;
uint g_attempt = 0;
long g_login = 0;
string g_server = "";
string g_trade_mode = "";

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
   int delays[] = {1, 2, 5, 10, 30};
   int index = (g_attempt < 4 ? (int)g_attempt : 4);
   g_next_attempt = GetTickCount64() + (ulong)delays[index] * 1000;
   if(g_attempt < 4) g_attempt++;
   g_last_heartbeat = 0;
   g_last_snapshot = 0;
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
   g_login = AccountInfoInteger(ACCOUNT_LOGIN);
   g_server = AccountInfoString(ACCOUNT_SERVER);
   g_trade_mode = TradeMode();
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

ulong UtcNowMs()
{
   return (ulong)TimeGMT() * 1000;
}

string BoolText(const bool value)
{
   return value ? "true" : "false";
}

string DecimalText(const double value, const int digits)
{
   int precision = (int)MathMax(0, MathMin(16, digits));
   return JsonQuote(DoubleToString(value, precision));
}

string SymbolNameForSnapshot()
{
   return InpSymbol == "" ? _Symbol : InpSymbol;
}

bool SendEvent(const string kind, const string payload)
{
   g_sequence++;
   string id = StringFormat("ea-%I64d-%I64u-%u", ChartID(), GetTickCount64(), g_sequence);
   string message = "{\"protocol_version\":1,\"message_id\":" + JsonQuote(id) +
      ",\"correlation_id\":null,\"message_type\":" + JsonQuote(kind) +
      ",\"sent_at_unix_ms\":" + IntegerToString((long)UtcNowMs()) +
      ",\"payload\":" + payload + "}\n";
   uchar bytes[];
   int length = StringToCharArray(message, bytes, 0, WHOLE_ARRAY, CP_UTF8);
   if(length <= 1 || length - 2 > MAX_FRAME_BYTES)
   {
      Print("Rust bridge: event too large or encoding failed: ", kind);
      return false;
   }
   ResetLastError();
   int sent = SocketSend(g_socket, bytes, (uint)(length - 1));
   if(sent != length - 1)
   {
      PrintFormat("Rust bridge: %s send failed, bytes=%d/%d, error=%d",
                  kind, sent, length - 1, GetLastError());
      return false;
   }
   return true;
}

string ObservedPrefix()
{
   return "{\"observed_at_unix_ms\":" + IntegerToString((long)UtcNowMs());
}

string AccountPayload()
{
   return ObservedPrefix() +
      ",\"server\":" + JsonQuote(AccountInfoString(ACCOUNT_SERVER)) +
      ",\"currency\":" + JsonQuote(AccountInfoString(ACCOUNT_CURRENCY)) +
      ",\"trade_mode\":" + JsonQuote(TradeMode()) +
      ",\"margin_mode\":" + JsonQuote(MarginMode()) +
      ",\"trade_allowed\":" + BoolText((bool)AccountInfoInteger(ACCOUNT_TRADE_ALLOWED)) +
      ",\"expert_trade_allowed\":" + BoolText((bool)AccountInfoInteger(ACCOUNT_TRADE_EXPERT) &&
         (bool)MQLInfoInteger(MQL_TRADE_ALLOWED) && (bool)TerminalInfoInteger(TERMINAL_TRADE_ALLOWED)) +
      ",\"balance\":" + DecimalText(AccountInfoDouble(ACCOUNT_BALANCE), 8) +
      ",\"equity\":" + DecimalText(AccountInfoDouble(ACCOUNT_EQUITY), 8) +
      ",\"free_margin\":" + DecimalText(AccountInfoDouble(ACCOUNT_MARGIN_FREE), 8) +
      ",\"margin\":" + DecimalText(AccountInfoDouble(ACCOUNT_MARGIN), 8) + "}";
}

string OptionalSymbolDouble(const string symbol, const ENUM_SYMBOL_INFO_DOUBLE property)
{
   double value;
   return SymbolInfoDouble(symbol, property, value) ? DecimalText(value, 16) : "null";
}

string OptionalSymbolInteger(const string symbol, const ENUM_SYMBOL_INFO_INTEGER property)
{
   long value;
   return SymbolInfoInteger(symbol, property, value) ? IntegerToString(value) : "null";
}

string SymbolTradeMode(const string symbol)
{
   long value;
   if(!SymbolInfoInteger(symbol, SYMBOL_TRADE_MODE, value)) return "unknown";
   switch((ENUM_SYMBOL_TRADE_MODE)value)
   {
      case SYMBOL_TRADE_MODE_DISABLED: return "disabled";
      case SYMBOL_TRADE_MODE_LONGONLY: return "long_only";
      case SYMBOL_TRADE_MODE_SHORTONLY: return "short_only";
      case SYMBOL_TRADE_MODE_CLOSEONLY: return "close_only";
      case SYMBOL_TRADE_MODE_FULL: return "full";
   }
   return "unknown";
}

bool SendSymbolSnapshot(const string symbol)
{
   long digits;
   double point;
   if(!SymbolInfoInteger(symbol, SYMBOL_DIGITS, digits) ||
      !SymbolInfoDouble(symbol, SYMBOL_POINT, point))
   {
      Print("Rust bridge: symbol metadata unavailable: ", symbol);
      return true;
   }
   string payload = ObservedPrefix() + ",\"symbol\":" + JsonQuote(symbol) +
      ",\"digits\":" + IntegerToString(digits) +
      ",\"point\":" + DecimalText(point, (int)digits) +
      ",\"tick_size\":" + OptionalSymbolDouble(symbol, SYMBOL_TRADE_TICK_SIZE) +
      ",\"tick_value\":" + OptionalSymbolDouble(symbol, SYMBOL_TRADE_TICK_VALUE) +
      ",\"volume_min\":" + OptionalSymbolDouble(symbol, SYMBOL_VOLUME_MIN) +
      ",\"volume_max\":" + OptionalSymbolDouble(symbol, SYMBOL_VOLUME_MAX) +
      ",\"volume_step\":" + OptionalSymbolDouble(symbol, SYMBOL_VOLUME_STEP) +
      ",\"trade_mode\":" + JsonQuote(SymbolTradeMode(symbol)) +
      ",\"stops_level_points\":" + OptionalSymbolInteger(symbol, SYMBOL_TRADE_STOPS_LEVEL) +
      ",\"freeze_level_points\":" + OptionalSymbolInteger(symbol, SYMBOL_TRADE_FREEZE_LEVEL) + "}";
   return SendEvent("symbol_snapshot", payload);
}

bool SendQuote(const string symbol)
{
   MqlTick tick;
   long digits;
   if(!SymbolInfoTick(symbol, tick) || !SymbolInfoInteger(symbol, SYMBOL_DIGITS, digits) ||
      tick.bid <= 0 || tick.ask <= 0 || tick.time_msc <= 0) return true;
   // Both values use broker server time. Account for the server clock's
   // second resolution when estimating the age of the last tick.
   long server_now_upper_ms = (long)TimeTradeServer() * 1000 + 999;
   string tick_age = "null";
   if(server_now_upper_ms > 999 && tick.time_msc <= server_now_upper_ms)
      tick_age = IntegerToString(server_now_upper_ms - tick.time_msc);
   string payload = ObservedPrefix() + ",\"symbol\":" + JsonQuote(symbol) +
      ",\"bid\":" + DecimalText(tick.bid, (int)digits) +
      ",\"ask\":" + DecimalText(tick.ask, (int)digits) +
      ",\"tick_time_msc\":" + IntegerToString(tick.time_msc) +
      ",\"tick_age_ms_at_observation\":" + tick_age + "}";
   return SendEvent("quote", payload);
}

int PriceDigits(const string symbol)
{
   long digits;
   return SymbolInfoInteger(symbol, SYMBOL_DIGITS, digits) ? (int)digits : 8;
}

bool SendPositions()
{
   string payload = ObservedPrefix() + ",\"items\":[";
   bool first = true;
   int total = PositionsTotal();
   for(int i = 0; i < total; i++)
   {
      ulong ticket = PositionGetTicket(i);
      if(ticket == 0) return false;
      string symbol = PositionGetString(POSITION_SYMBOL);
      int digits = PriceDigits(symbol);
      string side = PositionGetInteger(POSITION_TYPE) == POSITION_TYPE_BUY ? "buy" : "sell";
      if(!first) payload += ",";
      first = false;
      payload += "{\"ticket\":" + IntegerToString((long)ticket) +
         ",\"identifier\":" + IntegerToString(PositionGetInteger(POSITION_IDENTIFIER)) +
         ",\"symbol\":" + JsonQuote(symbol) + ",\"side\":" + JsonQuote(side) +
         ",\"volume\":" + DecimalText(PositionGetDouble(POSITION_VOLUME), 8) +
         ",\"open_price\":" + DecimalText(PositionGetDouble(POSITION_PRICE_OPEN), digits) +
         ",\"stop_loss\":" + DecimalText(PositionGetDouble(POSITION_SL), digits) +
         ",\"take_profit\":" + DecimalText(PositionGetDouble(POSITION_TP), digits) +
         ",\"profit\":" + DecimalText(PositionGetDouble(POSITION_PROFIT), 8) +
         ",\"open_time_msc\":" + IntegerToString(PositionGetInteger(POSITION_TIME_MSC)) +
         ",\"magic\":" + IntegerToString(PositionGetInteger(POSITION_MAGIC)) +
         ",\"comment\":" + JsonQuote(PositionGetString(POSITION_COMMENT)) + "}";
   }
   return SendEvent("positions_snapshot", payload + "]}");
}

string PendingOrderType(const ENUM_ORDER_TYPE type)
{
   switch(type)
   {
      case ORDER_TYPE_BUY_LIMIT: return "buy_limit";
      case ORDER_TYPE_SELL_LIMIT: return "sell_limit";
      case ORDER_TYPE_BUY_STOP: return "buy_stop";
      case ORDER_TYPE_SELL_STOP: return "sell_stop";
      case ORDER_TYPE_BUY_STOP_LIMIT: return "buy_stop_limit";
      case ORDER_TYPE_SELL_STOP_LIMIT: return "sell_stop_limit";
   }
   return "";
}

bool SendOrders()
{
   string payload = ObservedPrefix() + ",\"items\":[";
   bool first = true;
   int total = OrdersTotal();
   for(int i = 0; i < total; i++)
   {
      ulong ticket = OrderGetTicket(i);
      if(ticket == 0) return false;
      string type = PendingOrderType((ENUM_ORDER_TYPE)OrderGetInteger(ORDER_TYPE));
      if(type == "") continue;
      string symbol = OrderGetString(ORDER_SYMBOL);
      int digits = PriceDigits(symbol);
      long expiry = OrderGetInteger(ORDER_TIME_EXPIRATION);
      if(!first) payload += ",";
      first = false;
      payload += "{\"ticket\":" + IntegerToString((long)ticket) +
         ",\"symbol\":" + JsonQuote(symbol) + ",\"order_type\":" + JsonQuote(type) +
         ",\"volume\":" + DecimalText(OrderGetDouble(ORDER_VOLUME_CURRENT), 8) +
         ",\"price\":" + DecimalText(OrderGetDouble(ORDER_PRICE_OPEN), digits) +
         ",\"stop_limit\":" + DecimalText(OrderGetDouble(ORDER_PRICE_STOPLIMIT), digits) +
         ",\"stop_loss\":" + DecimalText(OrderGetDouble(ORDER_SL), digits) +
         ",\"take_profit\":" + DecimalText(OrderGetDouble(ORDER_TP), digits) +
         ",\"expiry_msc\":" + (expiry > 0 ? IntegerToString(expiry * 1000) : "null") +
         ",\"magic\":" + IntegerToString(OrderGetInteger(ORDER_MAGIC)) +
         ",\"comment\":" + JsonQuote(OrderGetString(ORDER_COMMENT)) + "}";
   }
   return SendEvent("orders_snapshot", payload + "]}");
}

bool PublishTelemetry()
{
   ulong now = GetTickCount64();
   if(g_last_heartbeat == 0 || now - g_last_heartbeat >= 2000)
   {
      if(!SendEvent("heartbeat", ObservedPrefix() + "}")) return false;
      g_last_heartbeat = now;
   }
   string symbol = SymbolNameForSnapshot();
   if(g_last_snapshot == 0 || now - g_last_snapshot >= 5000)
   {
      if(!SendEvent("account_snapshot", AccountPayload()) ||
         !SendSymbolSnapshot(symbol) || !SendPositions() || !SendOrders()) return false;
      g_last_snapshot = now;
   }
   return SendQuote(symbol);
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

bool ReadAckPayload(const string s, int &p, bool &telemetry_requested)
{
   SkipSpace(s, p);
   if(p >= StringLen(s) || StringGetCharacter(s, p++) != 123) return false;
   while(p < StringLen(s))
   {
      string key;
      if(!ReadJsonString(s, p, key)) return false;
      SkipSpace(s, p);
      if(p >= StringLen(s) || StringGetCharacter(s, p++) != 58) return false;
      SkipSpace(s, p);
      int start = p;
      if(!SkipJsonValue(s, p, 0)) return false;
      if(key == "telemetry_requested")
         telemetry_requested = StringSubstr(s, start, p - start) == "true";
      SkipSpace(s, p);
      if(p >= StringLen(s)) return false;
      ushort separator = StringGetCharacter(s, p++);
      if(separator == 125) return true;
      if(separator != 44) return false;
   }
   return false;
}

bool ParseAck(const string s)
{
   int p = 0;
   bool version_ok = false, type_ok = false, correlation_ok = false, payload_seen = false;
   bool telemetry_requested = false;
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
      else if(key == "payload")
      {
         if(!ReadAckPayload(s, p, telemetry_requested)) return false;
         payload_seen = true;
      }
      else
      {
         int start = p;
         if(!SkipJsonValue(s, p, 0)) return false;
         if(key == "protocol_version") version_ok = (StringSubstr(s, start, p - start) == "1");
      }
      SkipSpace(s, p);
      if(p >= StringLen(s)) return false;
      ushort separator = StringGetCharacter(s, p++);
      if(separator == 125)
      {
         SkipSpace(s, p);
         return p == StringLen(s) && version_ok && type_ok && correlation_ok && payload_seen && telemetry_requested;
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
               Print("Rust bridge: invalid acknowledgement or telemetry not requested");
               CloseConnection();
               return;
            }
            g_ack_received = true;
            g_attempt = 0;
            SetStatus("connected; read-only telemetry");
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
      if(!SocketTimeouts(g_socket, 1000, 1000))
      {
         PrintFormat("Rust bridge: socket timeout setup failed, error=%d", GetLastError());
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
   if(g_socket == INVALID_HANDLE || !g_ack_received) return;
   if(AccountInfoInteger(ACCOUNT_LOGIN) != g_login ||
      AccountInfoString(ACCOUNT_SERVER) != g_server || TradeMode() != g_trade_mode ||
      !TerminalInfoInteger(TERMINAL_CONNECTED))
   {
      Print("Rust bridge: account or terminal state changed");
      CloseConnection();
      return;
   }
   if(!PublishTelemetry()) CloseConnection();
}

void OnDeinit(const int reason)
{
   EventKillTimer();
   CloseConnection();
   Comment("");
}
