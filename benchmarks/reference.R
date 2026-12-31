args <- commandArgs(trailingOnly=TRUE)
n <- as.integer(args[1])
runs <- as.integer(args[2])
passes <- as.integer(args[3])
f <- file(args[4], "rb")
rw <- readBin(f, "double", 8)
rho <- matrix(readBin(f, "double", 64), 8, byrow=TRUE)
threshold <- readBin(f, "double", 1)
df <- t(matrix(readBin(f, "double", 30*(n+1)), 30))
close(f)
today <- df[-1,]
prev <- df[-(n+1),]
years <- c(1,2,3,5,10,15,20,30)
sgn <- c(rep(1,5), rep(-1,25))
duration <- -expm1(-.05*(1:30))/.05 * sgn
dv <- sgn * (1:30)*1e-4
mapping <- sapply(1:8, function(i) approx(years, diag(8)[,i], xout=1:30)$y)*dv

ead <- function(v,a) {
    mult <- .05 + .95*exp(pmin(0,v)/a/1.9)
    1.4*(pmax(v,0)+mult*a)
}
kernel <- function() {
    v <- drop((prev-today) %*% sgn)
    sens <- today %*% mapping
    weighted <- sweep(sens,2,rw,"*")
    q <- rowSums((weighted %*% rho)*weighted)
    im <- sqrt(q*pmax(1,abs(rowSums(sens))/threshold))
    b <- drop(prev %*% (duration*((1:30)<=5)))
    c <- drop(prev %*% (duration*((1:30)>5)))
    a <- .005*sqrt(b*b+c*c+1.4*b*c)
    u <- ead(v,a)
    result <- cbind(v, im, u, pmin(u,ead(v,.3*a)))
    stopifnot(all(is.finite(result)))
    result
}
if (length(args)>5) {
    df <- t(df)
    a <- df[,1]*.005*abs(duration)
    kernel <- function() {
        v <- df[,1]-df[,-1]
        collateral <- matrix(0,30,n)
        for (i in 2:n) {
            c <- collateral[,i-1]
            mark <- v[,i-1]
            adjust <- abs(mark-c)>=.001
            c[adjust] <- mark[adjust]
            collateral[,i] <- c
        }
        net <- v-collateral
        rc <- pmax(net,.001)
        pfe <- .3*a*(.05+.95*exp(pmin(net,0)/(.3*a)/1.9))
        capped <- pmin(1.4*(rc+pfe),ead(v,a))
        result <- cbind(c(t(collateral)),c(t(rc)),c(t(pfe)),c(t(capped)))
        stopifnot(all(is.finite(result)))
        result
    }
}
for (i in seq_len(runs+2)) {
    start <- proc.time()[["elapsed"]]
    for (j in seq_len(passes)) out <- kernel()
    elapsed <- proc.time()[["elapsed"]]-start
    if (i>2) cat(sprintf("%.0f\n",elapsed*1e9))
}
writeBin(as.double(t(out)), args[5])
