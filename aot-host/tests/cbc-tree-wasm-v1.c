/* Freestanding bounded host reference; not Atto-generated guest parity. */
typedef __INT64_TYPE__ i64;
typedef __UINT32_TYPE__ u32;
#define LIMIT __INT64_MAX__
typedef struct { int node; i64 gen; } Slot;
typedef struct { int owner; i64 gen; } Handle;
static const int nodes[3]={0,3,5}, cap[6][2]={{3,3},{2,2},{3,3},{2,2},{2,3},{3,3}}, q[2][2]={{2,1},{1,2}};
static const u32 path[6]={1,3,5,11,21,53};
static int trace[4][21];
static void check(int x){if(!x)__builtin_trap();}
static int same(Slot a,Slot b){return a.node==b.node&&a.gen==b.gen;}
static int hs(Handle a,Handle b){return a.owner==b.owner&&a.gen==b.gen;}
static Handle none(void){return (Handle){-1,-1};}
static void charges(const Slot *s,int *u){for(int n=0;n<6;n++)for(int p=0;p<2;p++){int v=0;for(int o=0;o<2;o++)if(s[o].node>=0&&(path[s[o].node]&(1u<<n)))v+=q[o][p];u[2*n+p]=v;}}
static int valid(const Slot *s,Handle h){return h.owner>=0&&h.owner<2&&s[h.owner].node>=0&&s[h.owner].gen==h.gen;}
static Handle replace(Slot *s,int o,int n){if(s[o].gen==LIMIT)return none();i64 g=s[o].gen+1;if(n>=0&&g==LIMIT)return none();Slot c[2]={s[0],s[1]};c[o]=(Slot){n,g};int u[12];charges(c,u);for(int i=0;i<12;i++)if(u[i]>cap[i/2][i%2])return none();s[o]=c[o];return (Handle){o,g};}
static Handle reserve(Slot *s,int o,int n){return s[o].node<0?replace(s,o,n):none();}
static Handle transfer(Slot *s,Handle h,int n){return valid(s,h)&&s[h.owner].node!=n?replace(s,h.owner,n):none();}
static int retire(Slot *s,Handle h){return valid(s,h)&&replace(s,h.owner,-1).owner>=0;}
static void zero(const Slot *s){int u[12];charges(s,u);for(int i=0;i<12;i++)check(u[i]==0);}
int boundary(void){Slot s[2]={{-1,LIMIT-1},{-1,0}};Slot before=s[0];check(reserve(s,0,0).owner<0&&same(s[0],before));s[0].gen=LIMIT-2;Handle h=reserve(s,0,0);check(h.gen==LIMIT-1);before=s[0];check(transfer(s,h,3).owner<0&&same(s[0],before));check(retire(s,h)&&s[0].node==-1&&s[0].gen==LIMIT);zero(s);before=s[0];check(!retire(s,h)&&transfer(s,h,3).owner<0&&reserve(s,0,0).owner<0&&same(s[0],before));Handle other=reserve(s,1,5);check(retire(s,other)&&same(s[0],before));zero(s);return 1;}
int run(int history){check(history>=0&&history<104976);Slot s[2]={{-1,0},{-1,0}};Handle live[2]={none(),none()},old[2]={none(),none()};int stale=0,code=history;
for(int k=0;k<4;k++){int a=code%18;code/=18;int o=a%2,op=a/2,ok=0;Slot b[2]={s[0],s[1]};Handle l[2]={live[0],live[1]},d[2]={old[0],old[1]};
if(op<3&&live[o].owner<0){live[o]=reserve(s,o,nodes[op]);ok=live[o].owner>=0;}
else if(op>=3&&op<6&&live[o].owner>=0){Handle r=transfer(s,live[o],nodes[op-3]);if(r.owner>=0){old[o]=live[o];live[o]=r;ok=1;}}
else if(op==6&&live[o].owner>=0){check(retire(s,live[o]));old[o]=live[o];live[o]=none();ok=1;}
else if(op==7&&old[o].owner>=0){stale++;check(!retire(s,old[o]));}
else if(op==8&&old[o].owner>=0){stale++;check(transfer(s,old[o],5).owner<0);}
if(!ok)for(int i=0;i<2;i++)check(same(s[i],b[i])&&hs(live[i],l[i])&&hs(old[i],d[i]));
trace[k][0]=ok;charges(s,&trace[k][1]);for(int i=0;i<2;i++){check(live[i].owner<0?s[i].node<0:live[i].owner==i&&valid(s,live[i]));check(old[i].owner<0||(old[i].owner==i&&!valid(s,old[i])));int j=13+4*i;trace[k][j]=s[i].node;trace[k][j+1]=(int)s[i].gen;trace[k][j+2]=(int)live[i].gen;trace[k][j+3]=(int)old[i].gen;}}
for(int i=0;i<2;i++){if(live[i].owner>=0)check(retire(s,live[i]));}zero(s);return stale;}
int cell(int k,int j){check(k>=0&&k<4&&j>=0&&j<21);return trace[k][j];}
