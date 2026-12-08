// Source: 4399_TankTroublev40.swf | DefineSprite 'fluid' (cid=205, frames=1)

// --- Frame 1 ---
function addVolume(pos, size, initialVel) {
    _reg13 = Math.pow((m / rho), 0.5);
    _reg11 = (_reg13 * 0.87);
    _reg2 = (pos.x - size);
L_00083:
    if ((_reg2 < (pos.x + size))) {
        _reg1 = (pos.y - size);
    L_00125:
        if ((_reg1 < (pos.y + size))) {
            particles.push({x: ((_reg2 + Math.random()) - 0.5), y: ((_reg1 + Math.random()) - 0.5), vel: initialVel, force: {x: 0, y: 0}, pressure: 0, density: 0});
            _reg1 = (_reg1 + _reg11);
            goto L_00125;
        }
        _reg2 = (_reg2 + _reg11);
        goto L_00083;
    }
}
function SPH_ComputePressure() {
    _reg2 = 0;
L_00017:
    if ((_reg2 < particles.length)) {
        _reg7 = hSquared;
        _reg1 = 0;
    L_00066:
        if ((_reg1 < particles.length)) {
            if ((_reg2 == _reg1)) {
            } else {
                _reg4 = (particles[_reg1].x - particles[_reg2].x);
                _reg5 = (particles[_reg1].y - particles[_reg2].y);
                _reg6 = ((_reg4 * _reg4) + (_reg5 * _reg5));
                if ((hSquared > _reg6)) {
                    _reg3 = (hSquared - _reg6);
                    _reg7 = (_reg7 + ((_reg3 * _reg3) * _reg3));
                }
            }
            _reg1 = (_reg1 + 1);
            goto L_00066;
        }
        particles[_reg2].density = ((_reg7 * m) * W_poly6_kernel);
        particles[_reg2].pressure = (k * (particles[_reg2].density - rho));
        _reg2 = (_reg2 + 1);
        goto L_00017;
    }
}
function SPH_ComputeForces() {
    _reg1 = 0;
L_00017:
    if ((_reg1 < particles.length)) {
        _reg12 = 0;
        particles[_reg1].force.x = 0;
        particles[_reg1].force.y = 0;
        _reg2 = 0;
    L_00138:
        if ((_reg2 < particles.length)) {
            if ((_reg1 == _reg2)) {
            } else {
                _reg9 = (particles[_reg2].x - particles[_reg1].x);
                _reg10 = (particles[_reg2].y - particles[_reg1].y);
                _reg11 = ((_reg9 * _reg9) + (_reg10 * _reg10));
                if ((hSquared > _reg11)) {
                    _reg4 = Math.sqrt(_reg11);
                    _reg3 = (h - _reg4);
                    _reg5 = (_reg9 / _reg4);
                    _reg6 = (_reg10 / _reg4);
                    _reg5 = (_reg5 * (((((((-0.5 * W_spiky_gradient_kernel) * _reg3) * _reg3) * (particles[_reg1].pressure + particles[_reg2].pressure)) * (m / particles[_reg1].density)) * (m / particles[_reg2].density)) / _reg4));
                    _reg6 = (_reg6 * (((((((-0.5 * W_spiky_gradient_kernel) * _reg3) * _reg3) * (particles[_reg1].pressure + particles[_reg2].pressure)) * (m / particles[_reg1].density)) * (m / particles[_reg2].density)) / _reg4));
                    particles[_reg1].force.x = (particles[_reg1].force.x + _reg5);
                    particles[_reg1].force.y = (particles[_reg1].force.y + _reg6);
                    _reg7 = (particles[_reg2].vel.x - particles[_reg1].vel.x);
                    _reg8 = (particles[_reg2].vel.y - particles[_reg1].vel.y);
                    _reg7 = (_reg7 * (((((0.5 * W_viscosity_laplacian_kernel) * _reg3) * nu) * (m / particles[_reg1].density)) * (m / particles[_reg2].density)));
                    _reg8 = (_reg8 * (((((0.5 * W_viscosity_laplacian_kernel) * _reg3) * nu) * (m / particles[_reg1].density)) * (m / particles[_reg2].density)));
                    particles[_reg1].force.x = (particles[_reg1].force.x + _reg7);
                    particles[_reg1].force.y = (particles[_reg1].force.y + _reg8);
                }
            }
            _reg2 = (_reg2 + 1);
            goto L_00138;
        }
        _reg1 = (_reg1 + 1);
        goto L_00017;
    }
}
function integrate(dt) {
    _reg1 = 0;
L_00017:
    if ((_reg1 < particles.length)) {
        particles[_reg1].x = (particles[_reg1].x + (particles[_reg1].vel.x * dt));
        particles[_reg1].y = (particles[_reg1].y + (particles[_reg1].vel.y * dt));
        particles[_reg1].vel.x = (particles[_reg1].vel.x + (((particles[_reg1].force.x / m) * dt) * dt));
        particles[_reg1].vel.y = (particles[_reg1].vel.y + (((particles[_reg1].force.y / m) * dt) * dt));
        _reg1 = (_reg1 + 1);
        goto L_00017;
    }
}
function draw() {
    this.clear();
    this.lineStyle(3, 5592575);
    _reg2 = 0;
L_00059:
    if ((_reg2 < particles.length)) {
        this.moveTo(particles[_reg2].x, particles[_reg2].y);
        this.lineTo((particles[_reg2].x + 1), particles[_reg2].y);
        _reg2 = (_reg2 + 1);
        goto L_00059;
    }
}
var particles = new Array();
var h = 2.5;
var hSquared = (h * h);
var r = 1;
var m = 1;
var k = 1;
var rho = 0.1;
var nu = 100;
var W_poly6_kernel = (4 / ((3.141593 * h) * h));
var W_spiky_gradient_kernel = (-30 / ((3.141593 * h) * h));
var W_viscosity_laplacian_kernel = (60 / ((34.557519 * h) * h));
addVolume({x: 50, y: 45}, 4, {x: 0, y: 1});
addVolume({x: 53, y: 65}, 4, {x: 0, y: -1});
onEnterFrame = function() {
    if (_root.frozen) {
        return;
    }
    _reg2 = 0;
L_00036:
    if ((_reg2 < 40)) {
        SPH_ComputePressure();
        SPH_ComputeForces();
        integrate(0.05);
        _reg2 = (_reg2 + 1);
        goto L_00036;
    }
    draw();
};
