#define _POSIX_C_SOURCE 200809L
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>

enum { W = 64 };
typedef struct { double df[30][W+1]; } Block;
typedef struct {
    double rw[8], rho[8][8], threshold, duration[30], weight[30];
    size_t lo[30];
} Params;

static uint64_t now(void) {
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts)) abort();
    return UINT64_C(1000000000) * ts.tv_sec + ts.tv_nsec;
}

static inline double ead(double v, double a) {
    double mult = v >= 0 ? 1 : a == 0 ? .05 : .05 + .95*exp(v/a/1.9);
    return 1.4*(fmax(v,0) + mult*a);
}

static void evaluate(const Params *restrict p, const Block *restrict block,
                     double (*restrict out)[4], size_t n) {
    double pv[W]={0}, amounts[8][W]={{0}}, buckets[2][W]={{0}};
    for (int j=0; j<30; ++j) {
        const double *df=block->df[j];
        double sign=j<5?1:-1, duration=p->duration[j]*sign;
        double dv=sign*(j+1)*1e-4, w=p->weight[j];
        double *l=amounts[p->lo[j]], *h=amounts[p->lo[j]+1], *b=buckets[j>=5];
        for (int i=0; i<W; ++i) {
            pv[i]+=sign*(df[i]-df[i+1]);
            b[i]+=duration*df[i];
            l[i]+=dv*(1-w)*df[i+1];
            h[i]+=dv*w*df[i+1];
        }
    }
    double net[W]={0}, q[W]={0};
    for (int j=0; j<8; ++j) {
        for (int i=0; i<W; ++i) {
            net[i]+=amounts[j][i];
            amounts[j][i]*=p->rw[j];
        }
        double cross[W]={0};
        for (int k=0; k<j; ++k)
            for (int i=0; i<W; ++i)
                cross[i]+=p->rho[j][k]*amounts[k][i];
        for (int i=0; i<W; ++i) {
            double x=amounts[j][i];
            q[i]+=x*(x+2*cross[i]);
        }
    }
    for (size_t i=0; i<n; ++i) {
        double b=buckets[0][i], c=buckets[1][i], v=pv[i];
        double a=.005*sqrt(b*b+c*c+1.4*b*c);
        double u=ead(v,a);
        out[i][0]=v;
        out[i][1]=sqrt(q[i]*fmax(1,fabs(net[i])/p->threshold));
        out[i][2]=u;
        out[i][3]=fmin(u,ead(v,.3*a));
    }
}

#include <pthread.h>

typedef struct {
    size_t start, end, days;
    double *prices, (*out)[4], addons[30];
} Worker;

static void *vm(void *arg) {
    Worker *w=arg;
    for(size_t j=w->start;j<w->end;++j) {
        double *df=w->prices+j*(w->days+1);
        double c=0, a=w->addons[j], m=.3*a;
        for(size_t i=0;i<w->days;++i) {
            double v=df[0]-df[i+1], net=v-c;
            double rc=fmax(.001,net);
            double pfe=m*(net>=0 ? 1 : .05+.95*exp(net/m/1.9));
            double *row=w->out[j*w->days+i];
            row[0]=c;
            row[1]=rc;
            row[2]=pfe;
            row[3]=fmin(1.4*(rc+pfe),ead(v,a));
            if(fabs(net)>=.001) c=v;
        }
    }
    return NULL;
}

int main(int argc, char **argv) {
    if (argc!=4 && argc!=5) return 1;
    int paths=argc==5;
    size_t n=strtoul(argv[1],NULL,10), runs=strtoul(argv[2],NULL,10);
    size_t passes=strtoul(argv[3],NULL,10), nb=(n+W-1)/W;
    Block *blocks=calloc(nb,sizeof(Block));
    size_t count=paths?n*30:n;
    double (*out)[4]=calloc(count,sizeof(*out));
    double (*df)[30]=calloc(n+1,sizeof(*df));
    Params p;
    if (!blocks || !out || !df || fread(p.rw,8,8,stdin)!=8 ||
        fread(p.rho,8,64,stdin)!=64 || fread(&p.threshold,8,1,stdin)!=1 ||
        fread(df,sizeof(*df),n+1,stdin)!=n+1) return 1;
    const int years[]={1,2,3,5,10,15,20,30};
    for (int j=0; j<30; ++j) {
        int k=0;
        while (years[k+1]<j+1) ++k;
        p.lo[j]=k;
        p.weight[j]=(double)(j+1-years[k])/(years[k+1]-years[k]);
        p.duration[j]=-expm1(-.05*(j+1))/.05;
        for (size_t t=0;t<nb;++t)
            for (size_t i=0;i<=W;++i)
                blocks[t].df[j][i]=df[t*W+i<n?t*W+i:n][j];
    }
    Worker workers[4];
    double *prices=calloc(30*(n+1),sizeof(double));
    if(!prices) return 1;
    for(size_t j=0;j<30;++j) {
        for(size_t i=0;i<=n;++i) prices[j*(n+1)+i]=df[i][j];
    }
    for(size_t t=0;t<4;++t) {
        workers[t]=(Worker){8*t,t==3?30:8*(t+1),n,prices,out,{0}};
        for(int j=0;j<30;++j)
            workers[t].addons[j]=df[0][j]*.005*expm1(-.05*(j+1))/(-.05);
    }
    for (size_t run=0;run<runs+2;++run) {
        uint64_t start=now();
        for (size_t k=0;k<passes;++k) {
            __asm__ volatile("" : : "r"(blocks) : "memory");
            if(paths) {
                pthread_t threads[4];
                for(int i=1;i<4;++i)
                    if(pthread_create(&threads[i],NULL,vm,&workers[i])) abort();
                vm(&workers[0]);
                for(int i=1;i<4;++i)
                    if(pthread_join(threads[i],NULL)) abort();
            } else for (size_t t=0;t<nb;++t)
                evaluate(&p,&blocks[t],out+t*W,n-t*W<W?n-t*W:W);
            __asm__ volatile("" : : "r"(out) : "memory");
            int valid=1;
            for(size_t i=0;i<count;++i)
                for(int j=0;j<4;++j) valid &= isfinite(out[i][j]);
            if(!valid) abort();
        }
        if (run>=2) fprintf(stderr,"%llu\n",(unsigned long long)(now()-start));
    }
    int ok=fwrite(out,sizeof(*out),count,stdout)==count;
    free(prices); free(df); free(out); free(blocks);
    return !ok;
}
